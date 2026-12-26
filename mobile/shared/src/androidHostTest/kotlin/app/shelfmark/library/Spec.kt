package app.shelfmark.library

import io.ktor.client.HttpClient
import io.ktor.client.engine.mock.MockEngine
import io.ktor.client.engine.mock.MockRequestHandleScope
import io.ktor.client.request.HttpRequestData
import io.ktor.client.request.HttpResponseData
import io.ktor.http.HttpHeaders
import io.ktor.http.headers
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import java.io.File
import kotlin.test.assertTrue

private val spec = json.parseToJsonElement(File("../../docs/openapi.json").readText()).jsonObject
private val variable = Regex("""\{\w+\}""")

private fun JsonElement.parameters() =
    jsonObject["parameters"]
        ?.jsonArray
        .orEmpty()
        .map { it.jsonObject }
        .filter { it["in"] == JsonPrimitive("query") }
        .map { it["name"] }

private fun HttpRequestData.isKnown(): Boolean {
    val asked = url.encodedPath.replace("/api/v1/", "/api/").replace("/api/", "/api/v1/")
    return spec.getValue("paths").jsonObject.any { (path, operations) ->
        val operation = operations.jsonObject[method.value.lowercase()]
        operation != null &&
            Regex(path.replace(variable, "[^/]+")).matches(asked) &&
            url.parameters.names().all { JsonPrimitive(it) in operation.parameters() }
    }
}

internal fun mock(answer: suspend MockRequestHandleScope.(HttpRequestData) -> HttpResponseData) =
    HttpClient(
        MockEngine { request ->
            assertTrue(request.isKnown(), "${request.method.value} ${request.url} is not in docs/openapi.json")
            val found = answer(request)
            val headers =
                headers {
                    append(HttpHeaders.ContentType, "application/json")
                    appendAll(found.headers)
                }
            HttpResponseData(found.statusCode, found.requestTime, headers, found.version, found.body, found.callContext)
        },
    ) { shelfmark("test") }
