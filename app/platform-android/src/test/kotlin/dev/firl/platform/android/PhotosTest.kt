package dev.firl.platform.android

import kotlin.test.assertEquals
import org.junit.jupiter.api.Test

class PhotosTest {
    /** Photos are read scaled down by a power of two, never below the side wanted. */
    @Test
    fun largePhotosAreReadScaledDown() {
        assertEquals(1, Photos.sampleSize(256, 256))
        assertEquals(1, Photos.sampleSize(511, 256))
        assertEquals(2, Photos.sampleSize(512, 256))
        assertEquals(8, Photos.sampleSize(4_000, 256))
        assertEquals(64, Photos.sampleSize(65_535, 512), "a huge size a JPEG claims stays bounded")
        assertEquals(1, Photos.sampleSize(10, 256))
    }
}
