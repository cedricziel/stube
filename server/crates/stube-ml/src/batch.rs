use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, timeout_at};

struct Item<I, O, E> {
    input: I,
    reply: oneshot::Sender<Result<O, E>>,
}

struct Inner<I, O, E> {
    sender: mpsc::UnboundedSender<Item<I, O, E>>,
    queued: Arc<AtomicUsize>,
    max_queue: usize,
    max_batch: usize,
}

/// A bounded asynchronous queue that coalesces individual inputs into model batches.
pub struct BatchQueue<I, O, E> {
    inner: Arc<Inner<I, O, E>>,
}

impl<I, O, E> std::fmt::Debug for BatchQueue<I, O, E> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BatchQueue")
            .field("max_queue", &self.inner.max_queue)
            .field("max_batch", &self.inner.max_batch)
            .finish_non_exhaustive()
    }
}

impl<I, O, E> Clone for BatchQueue<I, O, E> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<I, O, E> BatchQueue<I, O, E>
where
    I: Send + 'static,
    O: Send + 'static,
    E: Send + 'static,
{
    /// Creates a queue and starts its worker on the current Tokio runtime.
    ///
    /// `max_queue` limits waiting inputs; an input is removed from this count when the
    /// worker begins its inference batch. The runner must return one result per input.
    ///
    /// # Panics
    ///
    /// Panics if either queue or batch capacity is zero.
    #[must_use]
    pub fn new<F, Fut>(max_batch: usize, max_queue: usize, batch_wait: Duration, runner: F) -> Self
    where
        F: Fn(Vec<I>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Vec<Result<O, E>>> + Send + 'static,
    {
        assert!(max_batch > 0);
        assert!(max_queue > 0);
        let (sender, receiver) = mpsc::unbounded_channel();
        let queued = Arc::new(AtomicUsize::new(0));
        tokio::spawn(run_batches(
            receiver,
            Arc::clone(&queued),
            max_batch,
            batch_wait,
            runner,
        ));
        Self {
            inner: Arc::new(Inner {
                sender,
                queued,
                max_queue,
                max_batch,
            }),
        }
    }

    /// Submits inputs in order and returns their results in the same order.
    ///
    /// Returns [`BatchError::Overloaded`] when the waiting queue is full or the request
    /// exceeds one model batch. The caller should reject oversized HTTP batches before
    /// calling this method.
    ///
    /// # Errors
    ///
    /// Returns [`BatchError::Overloaded`] if the queue has no room, or
    /// [`BatchError::BatchTooLarge`] if the request exceeds the batch capacity. Returns
    /// [`BatchError::Closed`] if the worker has stopped before replying.
    pub async fn submit(&self, inputs: Vec<I>) -> Result<Vec<Result<O, E>>, BatchError> {
        if inputs.len() > self.inner.max_batch {
            return Err(BatchError::BatchTooLarge);
        }
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        reserve(&self.inner.queued, inputs.len(), self.inner.max_queue)?;
        let mut replies = Vec::with_capacity(inputs.len());
        let mut remaining = inputs.len();
        for input in inputs {
            let (reply, result) = oneshot::channel();
            if self.inner.sender.send(Item { input, reply }).is_err() {
                self.inner.queued.fetch_sub(remaining, Ordering::AcqRel);
                return Err(BatchError::Closed);
            }
            remaining -= 1;
            replies.push(result);
        }
        let mut results = Vec::with_capacity(replies.len());
        for reply in replies {
            results.push(reply.await.map_err(|_| BatchError::Closed)?);
        }
        Ok(results)
    }
}

/// Failure to accept or complete a queued inference request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BatchError {
    /// The waiting queue has no room for all inputs in the request.
    Overloaded,
    /// The request contains more inputs than the model's maximum batch size.
    BatchTooLarge,
    /// The selected model cannot be loaded within the configured memory budget.
    MemoryLimit,
    /// The worker stopped before returning a result.
    Closed,
}

fn reserve(queued: &AtomicUsize, count: usize, max_queue: usize) -> Result<(), BatchError> {
    let mut current = queued.load(Ordering::Acquire);
    loop {
        let next = current
            .checked_add(count)
            .filter(|next| *next <= max_queue)
            .ok_or(BatchError::Overloaded)?;
        match queued.compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return Ok(()),
            Err(actual) => current = actual,
        }
    }
}

async fn run_batches<I, O, E, F, Fut>(
    mut receiver: mpsc::UnboundedReceiver<Item<I, O, E>>,
    queued: Arc<AtomicUsize>,
    max_batch: usize,
    batch_wait: Duration,
    runner: F,
) where
    I: Send + 'static,
    O: Send + 'static,
    E: Send + 'static,
    F: Fn(Vec<I>) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Vec<Result<O, E>>> + Send + 'static,
{
    while let Some(first) = receiver.recv().await {
        let mut batch = Vec::with_capacity(max_batch);
        batch.push(first);
        let deadline = Instant::now() + batch_wait;
        while batch.len() < max_batch {
            match timeout_at(deadline, receiver.recv()).await {
                Ok(Some(item)) => batch.push(item),
                Ok(None) | Err(_) => break,
            }
        }
        queued.fetch_sub(batch.len(), Ordering::AcqRel);
        let (inputs, replies): (Vec<_>, Vec<_>) = batch
            .into_iter()
            .map(|item| (item.input, item.reply))
            .unzip();
        let outputs = runner(inputs).await;
        if outputs.len() != replies.len() {
            continue;
        }
        for (reply, output) in replies.into_iter().zip(outputs) {
            let _ = reply.send(output);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use super::BatchQueue;

    #[tokio::test]
    async fn four_concurrent_requests_share_one_inference() {
        let calls = Arc::new(AtomicUsize::new(0));
        let runner_calls = Arc::clone(&calls);
        let queue = BatchQueue::new(
            16,
            64,
            Duration::from_millis(20),
            move |items: Vec<usize>| {
                runner_calls.fetch_add(1, Ordering::SeqCst);
                async move { items.into_iter().map(Ok::<_, ()>).collect() }
            },
        );

        let requests: Vec<_> = (0..4)
            .map(|request| {
                let queue = queue.clone();
                tokio::spawn(async move { queue.submit(vec![request; 4]).await.unwrap() })
            })
            .collect();
        for (request, task) in requests.into_iter().enumerate() {
            assert_eq!(task.await.unwrap(), vec![Ok(request); 4]);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
