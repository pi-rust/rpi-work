package com.pirust.rpiwork

import java.io.ByteArrayOutputStream
import java.io.InputStream

// A provider can omit or falsify OpenableColumns.SIZE, including on pipes.
internal fun readSharedBytes(input: InputStream, remaining: Int, checkActive: () -> Unit = {}): ByteArray {
    val output = ByteArrayOutputStream()
    val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
    while (true) {
        checkActive()
        val size = input.read(buffer, 0, minOf(buffer.size, remaining - output.size() + 1))
        if (size < 0) break
        require(size > 0 && size <= remaining - output.size())
        output.write(buffer, 0, size)
    }
    require(output.size() > 0)
    return output.toByteArray()
}
