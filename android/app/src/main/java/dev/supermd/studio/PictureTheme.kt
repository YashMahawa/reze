package dev.supermd.studio

/**
 * Whether a diagram is drawn in its dark palette. A Mermaid diagram that the
 * theme appearance will recolour is drawn light first, as an SVG picture is:
 * recolouring a dark drawing turned its labels into the paper colour.
 */
internal fun vectorDark(mermaid: Boolean, dark: Boolean, svgMode: String): Boolean =
    dark && (!mermaid || svgMode == "original" || svgMode == "contrast")

/**
 * A picture recoloured for the theme, as on the desktop apps (GTK `assets.rs`):
 * - auto: a drawing's neutral ink and paper (greys, white, black) take the
 *   theme's ink and paper; coloured parts keep their hue. Photos and
 *   screenshots ([vector] false and not [diagramLike]) are left alone.
 * - monochrome: the whole picture in the theme's ink on its paper.
 * - invert-dark: inverted in dark themes only.
 * - contrast: on a light backing, so dark lines read on a dark page.
 */
internal fun adaptPicture(source: android.graphics.Bitmap, mode: String, dark: Boolean, paper: Int, ink: Int, vector: Boolean): android.graphics.Bitmap {
    if (mode == "original" || (mode == "invert-dark" && !dark)) return source
    val w = source.width; val h = source.height
    val pixels = IntArray(w * h)
    source.getPixels(pixels, 0, w, 0, 0, w, h)
    if (!adaptPixels(pixels, w, h, mode, dark, paper, ink, vector)) return source
    return android.graphics.Bitmap.createBitmap(pixels, w, h, android.graphics.Bitmap.Config.ARGB_8888)
}

private fun luma(c: Int) = ((c shr 16 and 255) * 54 + (c shr 8 and 255) * 183 + (c and 255) * 19) / 256
private fun spread(c: Int): Int {
    val r = c shr 16 and 255; val g = c shr 8 and 255; val b = c and 255
    return maxOf(r, g, b) - minOf(r, g, b)
}

/** [adaptPicture] on unpremultiplied ARGB [pixels]; false when they stay as they are. */
internal fun adaptPixels(pixels: IntArray, w: Int, h: Int, mode: String, dark: Boolean, paper: Int, ink: Int, vector: Boolean): Boolean {
    if (mode == "original" || (mode == "invert-dark" && !dark)) return false
    if (mode == "auto" && !vector && !diagramLike(pixels, w, h)) return false
    // A sparse look at the drawing's own paper: light, or already dark.
    var light = 0; var deep = 0; var samples = 0
    for (i in pixels.indices step 67) {
        samples++
        val c = pixels[i]
        if (c ushr 24 <= 200) continue
        val tone = luma(c)
        if (tone > 180) light++
        if (tone < 76) deep++
    }
    val darkPaper = deep > light * 4 && deep > samples / 2
    // A light drawing on a dark page: its dark coloured ink is lifted until it reads.
    val lightDrawing = vector && dark && mode == "auto" && light > deep * 4 && light > samples / 2
    val minimumInk = minOf(luma(paper) + 100, 180)
    val pr = paper shr 16 and 255; val pg = paper shr 8 and 255; val pb = paper and 255
    val ir = ink shr 16 and 255; val ig = ink shr 8 and 255; val ib = ink and 255
    for (i in pixels.indices) {
        val c = pixels[i]; val a = c ushr 24
        var r = c shr 16 and 255; var g = c shr 8 and 255; var b = c and 255
        if (mode == "contrast") {
            val back = if (dark) 235 else 246
            r = (r * a + back * (255 - a)) / 255; g = (g * a + back * (255 - a)) / 255; b = (b * a + back * (255 - a)) / 255
            pixels[i] = (0xff shl 24) or (r shl 16) or (g shl 8) or b
            continue
        }
        if (a == 0) continue
        if (mode == "invert-dark") { pixels[i] = c xor 0x00ffffff; continue }
        val range = spread(c)
        val lum = luma(c)
        val originalInk = lightDrawing && lum < 135
        // How neutral the pixel is: 1 for greys, 0 for clearly coloured. A
        // vector's pale node fills darken too; a picture keeps GTK's tighter rule.
        val neutral = when {
            mode == "monochrome" || originalInk && maxOf(r, g, b) < 105 && range <= 42 -> 1f
            else -> (1f - range / if (vector) 64f else 34f).coerceIn(0f, 1f)
        }
        if (neutral > 0f) {
            val tone = if (darkPaper) lum else 255 - lum
            val tr = (ir * tone + pr * (255 - tone)) / 255
            val tg = (ig * tone + pg * (255 - tone)) / 255
            val tb = (ib * tone + pb * (255 - tone)) / 255
            r += ((tr - r) * neutral).toInt(); g += ((tg - g) * neutral).toInt(); b += ((tb - b) * neutral).toInt()
        }
        if (originalInk) {
            val now = (r * 54 + g * 183 + b * 19) / 256
            if (now < minimumInk) {
                val amount = minimumInk - now
                r += (255 - r) * amount / (255 - now); g += (255 - g) * amount / (255 - now); b += (255 - b) * amount / (255 - now)
            }
        }
        pixels[i] = (a shl 24) or (r shl 16) or (g shl 8) or b
    }
    return true
}

/**
 * Whether pixels read as a diagram (GTK `diagram_like`): mostly flat paper
 * (light, dark or transparent), a handful of colours, and almost no grey haze
 * at thumbnail size, where a screenshot's small text and a photo's detail turn grey.
 */
internal fun diagramLike(pixels: IntArray, width: Int, height: Int): Boolean {
    if (width <= 0 || height <= 0 || pixels.size < width * height) return false
    var samples = 0; var light = 0; var dark = 0; var opaque = 0
    val bins = IntArray(4096)
    for (y in 0 until height step maxOf(height / 120, 1)) for (x in 0 until width step maxOf(width / 120, 1)) {
        val c = pixels[y * width + x]
        samples++
        if (c ushr 24 < 128) { light++; dark++; continue }
        opaque++
        if (spread(c) <= 24) {
            val tone = luma(c)
            if (tone >= 225) light++
            if (tone < 40) dark++
        }
        bins[((c shr 20 and 15) shl 8) or ((c shr 12 and 15) shl 4) or (c shr 4 and 15)]++
    }
    if (maxOf(light, dark) < 0.6 * samples) return false
    bins.sort()
    if (bins.takeLast(8).sum() < 0.85 * opaque) return false
    // Box-filter to 160 columns over the paper and measure the grey.
    val columns = minOf(width, 160)
    val rows = maxOf(height * columns / width, 1)
    val backdrop = if (light >= dark) 255 else 0
    val cells = IntArray(columns * rows * 4)
    for (y in 0 until height) {
        val row = (y.toLong() * rows / height).toInt() * columns
        for (x in 0 until width) {
            val c = pixels[y * width + x]
            val cell = (row + x * columns / width) * 4
            val a = c ushr 24
            for (channel in 0..2) cells[cell + channel] += ((c shr (16 - 8 * channel) and 255) * a + backdrop * (255 - a)) / 255
            cells[cell + 3]++
        }
    }
    var grey = 0
    for (cell in cells.indices step 4) {
        val n = cells[cell + 3]
        if (n == 0) continue
        val c = (minOf(cells[cell] / n, 255) shl 16) or (minOf(cells[cell + 1] / n, 255) shl 8) or minOf(cells[cell + 2] / n, 255)
        if (luma(c) in 60..215 && spread(c) <= 30) grey++
    }
    return grey < 0.066 * (columns * rows)
}
