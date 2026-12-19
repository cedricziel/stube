package dev.stube.photos

import android.content.ContentResolver
import android.content.ContentValues
import android.os.Environment
import android.provider.MediaStore
import android.system.ErrnoException
import android.system.OsConstants
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.Files

/** Why the photo library refused a copy. The codes are the ones Dart reads. */
enum class PhotoSaveFailure(val code: String) {
    NoSpace("no_space"),
    Unsupported("unsupported"),
    Other("other"),
}

class PhotoSaveException(val failure: PhotoSaveFailure, cause: Throwable? = null) :
    Exception(failure.code, cause)

/**
 * Adds an original file to the shared Pictures collection, all or nothing.
 *
 * The row is inserted pending, so no other app sees it while it is written. It is published only
 * after the stream closed, and it is deleted if anything fails, so a full disk or a write error
 * leaves no partial photo behind. The bytes are copied as they are, which keeps the metadata.
 * Android 10 and later (the app's minSdk) need no permission to add to this collection.
 */
object PhotoSaver {
    fun save(resolver: ContentResolver, source: File, displayName: String, mimeType: String) {
        // A link could point anywhere; only the plain file the app wrote is added.
        if (!source.isFile || Files.isSymbolicLink(source.toPath())) {
            throw PhotoSaveException(PhotoSaveFailure.Unsupported)
        }
        val pending = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, displayName)
            put(MediaStore.MediaColumns.MIME_TYPE, mimeType)
            put(MediaStore.MediaColumns.RELATIVE_PATH, Environment.DIRECTORY_PICTURES)
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val inserted = try {
            resolver.insert(
                MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY),
                pending,
            )
        } catch (error: Throwable) {
            throw PhotoSaveException(failureOf(error), error)
        }
        val uri = inserted ?: throw PhotoSaveException(PhotoSaveFailure.Other)
        try {
            val output = resolver.openOutputStream(uri, "w")
                ?: throw PhotoSaveException(PhotoSaveFailure.Other)
            output.use { out ->
                FileInputStream(source).use { input -> input.copyTo(out) }
                out.flush()
                (out as? FileOutputStream)?.let { runCatching { it.fd.sync() } }
            }
            val published = ContentValues().apply {
                put(MediaStore.MediaColumns.IS_PENDING, 0)
            }
            if (resolver.update(uri, published, null, null) < 1) {
                throw PhotoSaveException(PhotoSaveFailure.Other)
            }
        } catch (error: Throwable) {
            runCatching { resolver.delete(uri, null, null) }
            if (error is PhotoSaveException) throw error
            throw PhotoSaveException(failureOf(error), error)
        }
    }

    internal fun failureOf(error: Throwable): PhotoSaveFailure {
        var cause: Throwable? = error
        while (cause != null) {
            if (cause is ErrnoException && cause.errno == OsConstants.ENOSPC) {
                return PhotoSaveFailure.NoSpace
            }
            if (cause is IOException && cause.message?.contains("ENOSPC") == true) {
                return PhotoSaveFailure.NoSpace
            }
            if (cause is IllegalArgumentException) return PhotoSaveFailure.Unsupported
            cause = cause.cause
        }
        return PhotoSaveFailure.Other
    }
}
