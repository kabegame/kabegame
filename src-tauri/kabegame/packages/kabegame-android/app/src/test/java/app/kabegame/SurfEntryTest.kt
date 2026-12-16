package app.kabegame

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SurfEntryTest {
  private fun check(expected: String?, text: String) =
    assertEquals(text, expected, SurfEntry.firstHttpUrl(text))

  @Test
  fun plainUrl() {
    check("https://example.com/a?b=1&c=%E5%8A%A8#d", "https://example.com/a?b=1&c=%E5%8A%A8#d")
    check("https://example.com", "标题\nhttps://example.com\n来自某应用")
    check("HTTPS://Example.com/A", "HTTPS://Example.com/A")
  }

  @Test
  fun stopsAtChineseTextAndPunctuation() {
    check("http://example.com/a/AbC1", "😆 看看 😆 http://example.com/a/AbC1，复制本条信息，打开【某应用】")
    check("https://example.com/abc", "【标题】https://example.com/abc复制打开")
    check("https://example.com/abc", "“https://example.com/abc”。")
  }

  @Test
  fun trimsTrailingPunctuation() {
    check("https://example.com/a", "See https://example.com/a.")
    check("https://example.com/a", "(https://example.com/a)")
    check("https://example.com/a_(b)", "https://example.com/a_(b)")
    check("https://example.com/a_(b)", "(see https://example.com/a_(b)).")
    check("https://example.com/a", "[link](https://example.com/a)!")
  }

  @Test
  fun firstOfSeveral() = check("https://a.example/1", "https://a.example/1 https://b.example/2")

  @Test
  fun noUrl() {
    assertNull(SurfEntry.firstHttpUrl("没有网址 example.com ftp://example.com"))
    assertNull(SurfEntry.firstHttpUrl(""))
  }
}
