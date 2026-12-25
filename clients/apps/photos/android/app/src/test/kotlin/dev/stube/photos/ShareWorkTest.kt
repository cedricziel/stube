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
    fun `only another network choice replaces the work there is`() {
        assertEquals(ExistingWorkPolicy.KEEP, ShareWork.policyFor(before = null, now = false))
        assertEquals(ExistingWorkPolicy.KEEP, ShareWork.policyFor(before = false, now = false))
        assertEquals(ExistingWorkPolicy.REPLACE, ShareWork.policyFor(before = false, now = true))
    }
}
