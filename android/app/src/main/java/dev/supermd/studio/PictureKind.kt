package dev.supermd.studio

private fun luma(c: Int) = ((c shr 16 and 255) * 54 + (c shr 8 and 255) * 183 + (c and 255) * 19) / 256
private fun spread(c: Int): Int {
    val r = c shr 16 and 255; val g = c shr 8 and 255; val b = c and 255
    return maxOf(r, g, b) - minOf(r, g, b)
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
