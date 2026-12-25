package app.shelfmark.library

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive

private const val SHORTEST = 12
private val browsers = listOf("Edg/" to "Edge", "Firefox/" to "Firefox", "Chrome/" to "Chrome", "Safari/" to "Safari")
private val systems =
    listOf(
        "Android" to "Android",
        "iPhone" to "iOS",
        "iPad" to "iOS",
        "Windows" to "Windows",
        "Mac OS X" to "macOS",
        "Linux" to "Linux",
    )

@Serializable
data class Login(
    val id: String,
    val lastSeen: Long,
    private val agent: String = "",
    val current: Boolean = false,
) {
    val device: String
        get() {
            if (!agent.startsWith("Mozilla/")) return agent.ifEmpty { "Unknown device" }

            fun find(names: List<Pair<String, String>>) = names.find { it.first in agent }?.second
            return listOfNotNull(find(browsers) ?: "Browser", find(systems)).joinToString(" on ")
        }
}

@Serializable
data class Member(
    val id: Long,
    val name: String,
    private val role: String = "member",
    val disabled: Boolean = false,
    private val hasPassword: Boolean = true,
) {
    val isAdmin get() = role == "admin"
    val facts get() =
        listOfNotNull(
            if (isAdmin) "Admin" else "Member",
            "Disabled".takeIf { disabled },
            "No password set".takeIf { !hasPassword },
        ).joinToString(" · ")
    val deletion get() =
        Fact(
            "Delete $name?",
            "They can no longer sign in and their Audible sign-in is removed from the server. Their reading progress and notes are kept.",
        )
}

fun passwordProblem(
    password: String,
    repeated: String,
) = when {
    password.length < SHORTEST -> "The password needs at least $SHORTEST characters."
    password != repeated -> "The passwords are not the same."
    else -> null
}

class People internal constructor(
    private val tell: suspend (suspend (Server) -> Unit) -> String?,
) {
    private val known = MutableStateFlow<List<Member>?>(null)
    private val open = MutableStateFlow<List<Login>?>(null)

    val members: StateFlow<List<Member>?> = known.asStateFlow()
    val logins: StateFlow<List<Login>?> = open.asStateFlow()

    internal fun clear() {
        known.value = null
        open.value = null
    }

    suspend fun loadMembers(): String? = tell { known.value = it.members() }

    suspend fun loadLogins(): String? =
        tell { server ->
            open.value = server.logins().sortedWith(compareByDescending<Login> { it.current }.thenByDescending { it.lastSeen })
        }

    suspend fun signOut(login: Login): String? =
        tell { server ->
            server.removeLogin(login.id)
            open.update { all -> all?.filter { it.id != login.id } }
        }

    suspend fun changePassword(
        current: String,
        password: String,
    ): String? = tell { it.changePassword(current, password) }.also { if (it == null) loadLogins() }

    suspend fun add(
        name: String,
        password: String,
        isAdmin: Boolean,
    ): String? =
        tell { server ->
            val added = server.addMember(name.trim(), password, role(isAdmin))
            known.update { it.orEmpty() + added }
        }

    suspend fun setAdmin(
        member: Member,
        on: Boolean,
    ): String? = change(member, "role" to JsonPrimitive(role(on)))

    suspend fun setDisabled(
        member: Member,
        on: Boolean,
    ): String? = change(member, "disabled" to JsonPrimitive(on))

    suspend fun setPassword(
        member: Member,
        password: String,
    ): String? = change(member, "password" to JsonPrimitive(password))

    suspend fun delete(member: Member): String? =
        tell { server ->
            server.deleteMember(member.id)
            known.update { all -> all?.filter { it.id != member.id } }
        }

    private suspend fun change(
        member: Member,
        patch: Pair<String, JsonElement>,
    ): String? =
        tell { server ->
            val changed = server.changeMember(member.id, patch)
            known.update { all -> all?.map { if (it.id == changed.id) changed else it } }
        }

    private fun role(isAdmin: Boolean) = if (isAdmin) "admin" else "member"
}
