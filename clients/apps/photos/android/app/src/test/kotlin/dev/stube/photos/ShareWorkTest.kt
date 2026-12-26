package dev.stube.photos

import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import org.junit.Assert.assertEquals
import org.junit.Test

class ShareWorkTest {
    @Test
    fun `a share waits for wifi unless it allows mobile data, and never roams`() {
        assertEquals(NetworkType.UNMETERED, ShareWork.networkTypeFor(anyNetwork = false))
        assertEquals(NetworkType.NOT_ROAMING, ShareWork.networkTypeFor(anyNetwork = true))
    }

    @Test
    fun `mobile data once asked for stays until nothing is left`() {
        assertEquals(false, ShareWork.widened(before = null, now = false))
        assertEquals(true, ShareWork.widened(before = false, now = true))
        assertEquals(true, ShareWork.widened(before = true, now = false))
    }

    @Test
    fun `work there is gets a successor, and a wider network replaces it`() {
        val successor = ExistingWorkPolicy.APPEND_OR_REPLACE
        assertEquals(successor, ShareWork.policyFor(before = null, now = false))
        assertEquals(successor, ShareWork.policyFor(before = false, now = false))
        assertEquals(successor, ShareWork.policyFor(before = true, now = true))
        assertEquals(ExistingWorkPolicy.REPLACE, ShareWork.policyFor(before = false, now = true))
        assertEquals(ExistingWorkPolicy.REPLACE, ShareWork.policyFor(before = null, now = true))
    }
}
