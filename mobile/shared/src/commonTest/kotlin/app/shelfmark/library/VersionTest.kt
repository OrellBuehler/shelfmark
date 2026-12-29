package app.shelfmark.library

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class VersionTest {
    @Test
    fun theOlderSideIsToBeUpdated() {
        assertNull(versionProblem("2.0.0", "2.0.0"))
        val server = "Your server is older than the app, so some things may not work. Update the server to 2.10.0."
        assertEquals(server, versionProblem("2.10.0", "2.9.1"))
        assertEquals(server, versionProblem("2.10.0", "1.15.0"))
        assertEquals("Your app is older than the server. Update the app to 2.0.1.", versionProblem("2.0.0", "2.0.1"))
    }
}
