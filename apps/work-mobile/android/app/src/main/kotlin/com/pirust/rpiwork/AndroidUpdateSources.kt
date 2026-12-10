package com.pirust.rpiwork

import java.io.IOException
import java.net.URI

private val gitHubReleasePath = Regex("/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+/releases/download/[A-Za-z0-9_.+-]+/[A-Za-z0-9_.+-]+")

/** Use the desktop order for public release files and honor a custom publisher. */
internal fun androidUpdateSources(publisher: URI, cdn: URI, accelerator: URI?): List<URI> {
    if (!publisher.host.equals("github.com", ignoreCase = true) ||
        !gitHubReleasePath.matches(publisher.rawPath)) {
        return listOf(publisher)
    }
    return buildList {
        if (publisher.rawPath.startsWith("/pi-rust/rpi-work/releases/download/")) {
            add(URI(cdn.toASCIIString().trimEnd('/') + publisher.rawPath.removePrefix("/pi-rust")))
        }
        if (accelerator != null) {
            add(URI("${accelerator.toASCIIString().trimEnd('/')}/$publisher"))
        }
        add(publisher)
    }.distinct()
}

internal fun <T> tryAndroidUpdateSources(sources: List<URI>, read: (URI) -> T): T {
    val publisher = sources.last()
    for (source in sources.dropLast(1)) {
        try {
            return read(source)
        } catch (_: IOException) {
            // Network failures and rejected packages fall through to the next source.
        }
    }
    return read(publisher)
}
