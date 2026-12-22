package dev.stube.photos

import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * Where an arriving share goes when more than one engine is attached to the process (a second
 * engine can start beside the first one): to the newest attached one, and to the one that is
 * left when it detaches; held until one is attached when none is.
 */
class ShareRouteTest {
    private class Sink(val name: String, val log: MutableList<String>) : ShareSink {
        override fun onIntent(intent: IntentSnapshot) {
            log += "$name:${intent.type}"
        }
    }

    private fun intent(type: String) = IntentSnapshot(ShareIntake.ACTION_SEND, type, emptyList(), emptyList(), "")

    @Test
    fun a_share_goes_to_the_newest_attached_engine() {
        val log = ArrayList<String>()
        val route = ShareRoute<Sink>()
        route.attach(Sink("a", log))
        route.attach(Sink("b", log))

        route.deliver(intent("x"))

        assertEquals(listOf("b:x"), log)
    }

    @Test
    fun the_engine_that_is_left_gets_the_next_share_when_the_newest_detaches() {
        val log = ArrayList<String>()
        val route = ShareRoute<Sink>()
        val first = Sink("a", log)
        val second = Sink("b", log)
        route.attach(first)
        route.attach(second)

        route.detach(second)
        route.deliver(intent("x"))

        assertEquals("not held for an engine that is not coming", listOf("a:x"), log)
    }

    @Test
    fun the_older_engine_detaching_leaves_the_newest_where_it_is() {
        val log = ArrayList<String>()
        val route = ShareRoute<Sink>()
        val first = Sink("a", log)
        route.attach(first)
        route.attach(Sink("b", log))

        route.detach(first)
        route.deliver(intent("x"))

        assertEquals(listOf("b:x"), log)
    }

    @Test
    fun a_share_with_no_engine_is_held_for_the_next_one_that_attaches() {
        val log = ArrayList<String>()
        val route = ShareRoute<Sink>()
        route.deliver(intent("x"))
        route.deliver(intent("y"))
        assertEquals(emptyList<String>(), log)

        route.attach(Sink("a", log))
        route.deliver(intent("z"))

        assertEquals(listOf("a:x", "a:y", "a:z"), log)
    }

    @Test
    fun shares_held_while_the_last_engine_was_gone_go_to_the_one_that_attaches_after() {
        val log = ArrayList<String>()
        val route = ShareRoute<Sink>()
        val only = Sink("a", log)
        route.attach(only)
        route.detach(only)

        route.deliver(intent("x"))
        route.attach(Sink("b", log))

        assertEquals(listOf("b:x"), log)
    }

    @Test
    fun detaching_an_engine_that_is_not_attached_changes_nothing() {
        val log = ArrayList<String>()
        val route = ShareRoute<Sink>()
        route.attach(Sink("a", log))

        route.detach(Sink("ghost", log))
        route.deliver(intent("x"))

        assertEquals(listOf("a:x"), log)
    }
}
