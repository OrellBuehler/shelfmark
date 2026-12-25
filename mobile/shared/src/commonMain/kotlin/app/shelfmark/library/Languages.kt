package app.shelfmark.library

private val languages =
    mapOf(
        "eng" to "English",
        "deu" to "German",
        "fra" to "French",
        "spa" to "Spanish",
        "ita" to "Italian",
        "por" to "Portuguese",
        "nld" to "Dutch",
        "swe" to "Swedish",
        "nor" to "Norwegian",
        "dan" to "Danish",
        "fin" to "Finnish",
        "isl" to "Icelandic",
        "pol" to "Polish",
        "ces" to "Czech",
        "slk" to "Slovak",
        "hun" to "Hungarian",
        "ron" to "Romanian",
        "bul" to "Bulgarian",
        "rus" to "Russian",
        "ukr" to "Ukrainian",
        "ell" to "Greek",
        "tur" to "Turkish",
        "heb" to "Hebrew",
        "ara" to "Arabic",
        "fas" to "Persian",
        "hin" to "Hindi",
        "ben" to "Bengali",
        "tha" to "Thai",
        "vie" to "Vietnamese",
        "ind" to "Indonesian",
        "zho" to "Chinese",
        "jpn" to "Japanese",
        "kor" to "Korean",
        "lat" to "Latin",
        "cat" to "Catalan",
        "eus" to "Basque",
        "glg" to "Galician",
        "hrv" to "Croatian",
        "srp" to "Serbian",
        "slv" to "Slovenian",
        "lit" to "Lithuanian",
        "lav" to "Latvian",
        "est" to "Estonian",
        "gle" to "Irish",
        "cym" to "Welsh",
        "afr" to "Afrikaans",
        "swa" to "Swahili",
        "gsw" to "Swiss German",
        "roh" to "Romansh",
        "epo" to "Esperanto",
    )

fun language(code: String): String = languages[code.lowercase()] ?: code

internal fun languageCode(name: String): String =
    languages.entries.find { it.value.equals(name.trim(), ignoreCase = true) }?.key ?: name.trim().lowercase()

internal fun languages(search: String): List<String> = languages.values.filter { it.startsWith(search.trim(), ignoreCase = true) }
