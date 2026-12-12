package dev.supermd.studio

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class SvgCleanAndFormatTest {
    @Test fun safeSvgIsReturnedUnchanged() {
        val bytes = """<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="red"/></svg>""".toByteArray()
        assertSame(bytes, cleanSvg(bytes))
    }

    @Test fun hostileSvgIsCleaned() {
        val hostile = """<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" onload="alert(1)">
            <script>alert(2)</script>
            <foreignObject><div xmlns="http://www.w3.org/1999/xhtml">hi</div></foreignObject>
            <style>@import url(https://evil.example/x.css); rect { fill: blue }</style>
            <image xlink:href="https://evil.example/track.png" width="1" height="1"/>
            <a href="javascript:alert(3)"><rect width="2" height="2" onclick="alert(4)"/></a>
            <rect width="3" height="3" fill="url(https://evil.example/p#g)"/>
            <use href="#keep"/>
            <circle id="keep" r="1"/>
        </svg>""".toByteArray()
        val text = String(cleanSvg(hostile), Charsets.UTF_8)
        requireSafeSvg(text.toByteArray())
        listOf("script", "foreignObject", "onload", "onclick", "evil.example", "javascript:", "@import").forEach {
            assertFalse("$it survived: $text", text.contains(it, ignoreCase = true))
        }
        assertTrue(text.contains("<circle"))
        assertTrue(text.contains("#keep"))
    }

    @Test fun nonSvgAndEntitiesAreRefused() {
        assertThrows(IllegalArgumentException::class.java) { cleanSvg("<html><body/></html>".toByteArray()) }
        assertThrows(IllegalArgumentException::class.java) {
            cleanSvg("""<!DOCTYPE svg [<!ENTITY x "y">]><svg xmlns="http://www.w3.org/2000/svg">&x;</svg>""".toByteArray())
        }
    }

    @Test fun agentsMaySayReze() {
        assertEquals("smd", agentWireFormat("reze"))
        assertEquals("smd", agentWireFormat("REZE"))
        assertEquals("smd", agentWireFormat("smd"))
        assertEquals("pdf", agentWireFormat("pdf"))
        val request = JSONObject().put("format", "reze").put("options", JSONObject().put("format", "reze"))
        normalizePortableFormat(request); normalizePortableFormat(request.getJSONObject("options"))
        assertEquals("smd", request.getString("format"))
        assertEquals("smd", request.getJSONObject("options").getString("format"))
    }
}
