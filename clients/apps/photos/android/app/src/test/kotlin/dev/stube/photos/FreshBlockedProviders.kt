package dev.stube.photos

import org.junit.rules.ExternalResource

/**
 * A test that cancels or abandons calls leaves them blocked in the process's registry until its
 * providers return; the next test, with the same authority, would find no place. Each such test
 * class starts and ends with an empty registry.
 */
class FreshBlockedProviders : ExternalResource() {
    override fun before() = BlockedProviders.process.resetForTests()

    override fun after() = BlockedProviders.process.resetForTests()
}
