package dev.firl.designsystem

import com.google.zxing.BinaryBitmap
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import com.google.zxing.LuminanceSource
import org.junit.Assert.assertEquals
import org.junit.Test

class QrModulesTest {
    /** A long meeting code fits and reads back the same. */
    @Test
    fun aMeetingCodeReadsBack() {
        val code = "firl1:" + "AB12".repeat(150)
        val modules = qrModules(code)
        val scale = 4
        val quiet = 4
        val n = modules.size
        val side = (n + 2 * quiet) * scale
        val pixels = ByteArray(side * side) { 0xFF.toByte() }
        for (y in 0 until n) for (x in 0 until n) if (modules[y][x]) {
            for (dy in 0 until scale) for (dx in 0 until scale) {
                pixels[((y + quiet) * scale + dy) * side + (x + quiet) * scale + dx] = 0
            }
        }
        val source = object : LuminanceSource(side, side) {
            override fun getRow(y: Int, row: ByteArray?): ByteArray = pixels.copyOfRange(y * side, (y + 1) * side)
            override fun getMatrix(): ByteArray = pixels
        }
        val read = QRCodeReader().decode(BinaryBitmap(HybridBinarizer(source)))
        assertEquals(code, read.text)
    }

    /** Why the Meet screen shows its code in capitals. */
    @Test
    fun capitalsMakeASmallerCode() {
        val code = "0f3a".repeat(195)
        assertEquals(93, qrModules(code).size)
        assertEquals(81, qrModules(code.uppercase()).size)
    }
}
