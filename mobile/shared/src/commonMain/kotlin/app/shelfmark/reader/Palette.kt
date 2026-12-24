package app.shelfmark.reader

enum class Palette(
    val background: Long,
    val surface: Long,
    val ink: Long,
    val muted: Long,
    val line: Long,
    val accent: Long,
    val onAccent: Long,
    val soft: Long,
    val softInk: Long,
) {
    Light(
        background = 0xFFE5F0EA,
        surface = 0xFFFCFEFD,
        ink = 0xFF111E18,
        muted = 0xFF56645E,
        line = 0xFFD9E2DE,
        accent = 0xFF0D5E42,
        onAccent = 0xFFFFFFFF,
        soft = 0xFFD4E9DE,
        softInk = 0xFF10553B,
    ),
    Dark(
        background = 0xFF080E0B,
        surface = 0xFF111916,
        ink = 0xFFEBF2EF,
        muted = 0xFF9FADA6,
        line = 0xFF29332E,
        accent = 0xFF71D6A3,
        onAccent = 0xFF07180F,
        soft = 0xFF1B3D2C,
        softInk = 0xFFB9ECCF,
    ),
}
