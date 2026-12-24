package dev.stube.photos

import androidx.work.NetworkType
import androidx.work.WorkInfo
import dev.stube.photos.BackgroundBackup.OnChange
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BackgroundBackupTest {
    @Test
    fun `wifi only waits for an unmetered network`() {
        assertEquals(NetworkType.UNMETERED, BackgroundBackup.networkTypeFor(true))
        assertEquals(NetworkType.CONNECTED, BackgroundBackup.networkTypeFor(false))
    }

    @Test
    fun `a change asks for a run unless a first attempt is waiting`() {
        fun on(vararg runs: Pair<WorkInfo.State, Int>) = BackgroundBackup.onChange(runs.toList())

        assertEquals(OnChange.ASK, on())
        assertEquals(OnChange.ASK, on(WorkInfo.State.RUNNING to 0))
        assertEquals(OnChange.ASK, on(WorkInfo.State.SUCCEEDED to 0))
        assertEquals(OnChange.LEAVE, on(WorkInfo.State.ENQUEUED to 0))
        assertEquals(OnChange.REPLACE, on(WorkInfo.State.ENQUEUED to 1))
        assertEquals(OnChange.LEAVE, on(WorkInfo.State.RUNNING to 0, WorkInfo.State.BLOCKED to 0))
    }

    @Test
    fun `a run is retried a few times and then left to the hourly one`() {
        assertTrue(BackgroundBackup.retries(0))
        assertTrue(BackgroundBackup.retries(2))
        assertFalse(BackgroundBackup.retries(3))
    }
}
