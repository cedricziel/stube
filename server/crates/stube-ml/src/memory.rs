use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use stube_ml_proto::catalog::{ModelKey, Task};

#[derive(Debug)]
struct LoadedModel {
    task: Task,
    estimate_mib: u64,
    last_used: Instant,
    active_requests: usize,
    visual_unloaded: bool,
}

#[derive(Debug, Default)]
struct State {
    loaded: BTreeMap<ModelKey, LoadedModel>,
    active_text: Option<ModelKey>,
}

/// Tracks estimated resident model memory and chooses idle models for unloading.
#[derive(Debug)]
pub struct MemoryManager {
    max_memory_mib: u64,
    idle_unload: Duration,
    keep_text_warm: bool,
    state: Mutex<State>,
}

impl MemoryManager {
    /// Creates an empty manager with the worker's memory and idle policies.
    #[must_use]
    pub fn new(max_memory_mib: u64, idle_unload: Duration, keep_text_warm: bool) -> Self {
        Self {
            max_memory_mib,
            idle_unload,
            keep_text_warm,
            state: Mutex::new(State::default()),
        }
    }

    /// Records a model load, evicting the oldest eligible idle models if required.
    ///
    /// Returns the keys that should be unloaded before loading `key`.
    ///
    /// # Errors
    ///
    /// Returns [`MemoryError::MemoryLimit`] when the model exceeds the configured budget
    /// or the loaded models do not have enough eligible idle memory to free.
    pub fn load(
        &self,
        key: ModelKey,
        task: Task,
        estimate_mib: u64,
        now: Instant,
    ) -> Result<Vec<ModelKey>, MemoryError> {
        if estimate_mib > self.max_memory_mib {
            return Err(MemoryError::MemoryLimit);
        }
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(model) = state.loaded.get_mut(&key) {
            model.last_used = now;
            return Ok(Vec::new());
        }
        let used = state
            .loaded
            .values()
            .map(|model| model.estimate_mib)
            .sum::<u64>();
        let mut candidates: Vec<_> = state
            .loaded
            .iter()
            .filter(|(candidate, model)| {
                now.saturating_duration_since(model.last_used) >= self.idle_unload
                    && model.active_requests == 0
                    && !(self.keep_text_warm
                        && state.active_text.as_ref() == Some(*candidate)
                        && model.task == Task::ImageText)
            })
            .map(|(key, model)| (key.clone(), model.last_used))
            .collect();
        candidates.sort_by_key(|(_, last_used)| *last_used);
        let mut evicted = Vec::new();
        if used.saturating_add(estimate_mib) > self.max_memory_mib {
            let mut freed = 0_u64;
            for (candidate, _) in candidates {
                let estimate = state.loaded[&candidate].estimate_mib;
                evicted.push(candidate);
                freed = freed.saturating_add(estimate);
                if used.saturating_sub(freed).saturating_add(estimate_mib) <= self.max_memory_mib {
                    break;
                }
            }
        }
        let freed = evicted
            .iter()
            .map(|key| state.loaded[key].estimate_mib)
            .sum::<u64>();
        if used.saturating_sub(freed).saturating_add(estimate_mib) > self.max_memory_mib {
            return Err(MemoryError::MemoryLimit);
        }
        for key in &evicted {
            state.loaded.remove(key);
        }
        if task == Task::ImageText {
            state.active_text = Some(key.clone());
        }
        state.loaded.insert(
            key,
            LoadedModel {
                task,
                estimate_mib,
                last_used: now,
                active_requests: 0,
                visual_unloaded: false,
            },
        );
        Ok(evicted)
    }

    /// Marks a loaded model as in use so idle unloading cannot free its memory.
    pub fn begin_use(&self, key: &ModelKey, now: Instant) -> bool {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(model) = state.loaded.get_mut(key) else {
            return false;
        };
        model.last_used = now;
        model.active_requests = model.active_requests.saturating_add(1);
        true
    }

    /// Releases an in-flight model use and refreshes its idle timestamp.
    pub fn end_use(&self, key: &ModelKey, now: Instant) {
        if let Some(model) = self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .loaded
            .get_mut(key)
        {
            model.active_requests = model.active_requests.saturating_sub(1);
            model.last_used = now;
        }
    }

    /// Removes a model from the accounting after its sessions are dropped.
    pub fn unload(&self, key: &ModelKey) -> bool {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let removed = state.loaded.remove(key).is_some();
        if state.active_text.as_ref() == Some(key) {
            state.active_text = None;
        }
        removed
    }

    /// Removes idle models while retaining the active text model when configured.
    pub fn unload_idle(&self, now: Instant) -> Vec<ModelKey> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let idle: Vec<_> = state
            .loaded
            .iter()
            .filter(|(key, model)| {
                now.saturating_duration_since(model.last_used) >= self.idle_unload
                    && model.active_requests == 0
                    && !(self.keep_text_warm
                        && state.active_text.as_ref() == Some(*key)
                        && model.task == Task::ImageText)
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in &idle {
            state.loaded.remove(key);
        }
        idle
    }

    /// Marks the idle active image-text model's visual tower for unloading.
    ///
    /// The catalog estimate remains charged while its text tower stays resident.
    pub fn unload_idle_visual(&self, now: Instant) -> Option<ModelKey> {
        if !self.keep_text_warm {
            return None;
        }
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let key = state.active_text.clone()?;
        let model = state.loaded.get_mut(&key)?;
        if model.task != Task::ImageText
            || model.visual_unloaded
            || model.active_requests != 0
            || now.saturating_duration_since(model.last_used) < self.idle_unload
        {
            return None;
        }
        model.visual_unloaded = true;
        Some(key)
    }

    /// Records that an image request has loaded the active model's visual tower again.
    pub fn visual_loaded(&self, key: &ModelKey) {
        if let Some(model) = self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .loaded
            .get_mut(key)
        {
            model.visual_unloaded = false;
        }
    }

    /// Estimated memory of the models still tracked as loaded.
    #[must_use]
    pub fn loaded_memory_mib(&self) -> u64 {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .loaded
            .values()
            .map(|model| model.estimate_mib)
            .sum()
    }

    /// The loaded model keys in catalog order.
    #[must_use]
    pub fn loaded_keys(&self) -> Vec<ModelKey> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .loaded
            .keys()
            .cloned()
            .collect()
    }
}

/// A model cannot fit in the configured estimated-memory budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MemoryError {
    /// Loading the model would exceed `max_memory`.
    #[error("loading the model would exceed max_memory")]
    MemoryLimit,
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use stube_ml_proto::catalog::{ModelKey, Task};

    use super::{MemoryError, MemoryManager};

    #[test]
    fn load_over_limit_is_refused_with_memory_limit() {
        let manager = MemoryManager::new(1, Duration::from_secs(60), true);
        let error = manager
            .load(
                "clip-xlmr-b32@1".parse().unwrap(),
                Task::ImageText,
                2,
                Instant::now(),
            )
            .unwrap_err();

        assert_eq!(error, MemoryError::MemoryLimit);
        assert_eq!(manager.loaded_memory_mib(), 0);
    }

    #[test]
    fn idle_unload_keeps_text_tower() {
        let manager = MemoryManager::new(4, Duration::from_secs(15), true);
        let now = Instant::now();
        let clip: ModelKey = "clip-xlmr-b32@1".parse().unwrap();
        let face: ModelKey = "retinaface@1".parse().unwrap();
        manager.load(clip.clone(), Task::ImageText, 2, now).unwrap();
        manager.load(face.clone(), Task::Face, 1, now).unwrap();

        let removed = manager.unload_idle(now + Duration::from_secs(16));

        assert_eq!(removed, vec![face]);
        assert_eq!(manager.loaded_keys(), vec![clip]);
    }

    #[test]
    fn idle_visual_unload_keeps_text_model_accounted_and_can_reload() {
        let manager = MemoryManager::new(4, Duration::from_secs(15), true);
        let now = Instant::now();
        let key: ModelKey = "clip-xlmr-b32@1".parse().unwrap();
        manager.load(key.clone(), Task::ImageText, 2, now).unwrap();

        let idle = now + Duration::from_secs(16);
        assert_eq!(manager.unload_idle_visual(idle), Some(key.clone()));
        assert_eq!(manager.unload_idle_visual(idle), None);
        assert_eq!(manager.loaded_keys(), vec![key.clone()]);
        assert_eq!(manager.loaded_memory_mib(), 2);
        assert_eq!(manager.unload_idle(idle), Vec::<ModelKey>::new());

        manager.visual_loaded(&key);
        assert_eq!(
            manager.unload_idle_visual(now + Duration::from_secs(32)),
            Some(key)
        );
    }

    #[test]
    fn active_model_is_not_unloaded() {
        let manager = MemoryManager::new(4, Duration::from_secs(15), false);
        let now = Instant::now();
        let key: ModelKey = "test-face@1".parse().unwrap();
        manager.load(key.clone(), Task::Face, 2, now).unwrap();
        assert!(manager.begin_use(&key, now));

        assert_eq!(
            manager.unload_idle(now + Duration::from_secs(16)),
            Vec::<ModelKey>::new()
        );

        manager.end_use(&key, now + Duration::from_secs(16));
        assert_eq!(
            manager.unload_idle(now + Duration::from_secs(32)),
            vec![key]
        );
    }
}
