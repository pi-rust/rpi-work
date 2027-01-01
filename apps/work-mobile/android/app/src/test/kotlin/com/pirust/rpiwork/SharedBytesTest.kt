package com.pirust.rpiwork

import java.io.ByteArrayInputStream
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class SharedBytesTest {
    @Test fun cancellationStopsTheNextChunk() {
        var active = true
        assertThrows(IllegalStateException::class.java) {
            readSharedBytes(ByteArrayInputStream(ByteArray(16384)), 16384) {
                check(active)
                active = false
            }
        }
    }

    @Test fun enforcesRemainingBatchBudgetIncludingTheLastByte() {
        val bytes = ByteArray(16384) { it.toByte() }
        assertArrayEquals(bytes, readSharedBytes(ByteArrayInputStream(bytes), bytes.size))
        for (remaining in listOf(0, bytes.size - 1)) {
            assertThrows(IllegalArgumentException::class.java) {
                readSharedBytes(ByteArrayInputStream(bytes), remaining)
            }
        }
        assertThrows(IllegalArgumentException::class.java) {
            readSharedBytes(ByteArrayInputStream(ByteArray(0)), bytes.size)
        }
    }
}
