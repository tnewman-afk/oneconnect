package app.oneconnect.android

import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.jsonObject

/** Native-owned sources may be released only after an explicit stop acknowledgement. */
internal fun commitConfirmedStop(reply: String, commit: () -> Unit) {
    val response = wireJson.parseToJsonElement(reply).jsonObject
    check(!response.containsKey("error") && response["result"] == JsonNull) { "The engine did not confirm disconnecting." }
    commit()
}
