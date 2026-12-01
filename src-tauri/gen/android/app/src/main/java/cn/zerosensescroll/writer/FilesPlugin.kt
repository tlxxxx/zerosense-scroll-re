package cn.zerosensescroll.writer

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import androidx.activity.result.ActivityResult
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import org.json.JSONArray
import java.io.File
import java.util.Locale

@InvokeArg
class OpenFilesArgs {
    lateinit var staging: String
    lateinit var extensions: Array<String>
    var directory = false
    var multiple = false
}

@InvokeArg
class SaveFileArgs {
    lateinit var source: String
    lateinit var filename: String
    lateinit var mime: String
}

@TauriPlugin
class FilesPlugin(private val activity: Activity) : Plugin(activity) {
    @Command
    fun openFiles(invoke: Invoke) {
        val args = invoke.parseArgs(OpenFilesArgs::class.java)
        val intent = if (args.directory) {
            Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
        } else {
            Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                type = "*/*"
                addCategory(Intent.CATEGORY_OPENABLE)
                putExtra(Intent.EXTRA_ALLOW_MULTIPLE, args.multiple)
            }
        }
        launch(invoke, intent, "onOpenFiles")
    }

    @Command
    fun saveFile(invoke: Invoke) {
        val args = invoke.parseArgs(SaveFileArgs::class.java)
        val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
            type = args.mime
            addCategory(Intent.CATEGORY_OPENABLE)
            putExtra(Intent.EXTRA_TITLE, args.filename)
        }
        launch(invoke, intent, "onSaveFile")
    }

    private fun launch(invoke: Invoke, intent: Intent, callback: String) {
        try {
            startActivityForResult(invoke, intent, callback)
        } catch (_: Exception) {
            invoke.reject("无法打开 Android 文件选择器")
        }
    }

    @ActivityCallback
    fun onSaveFile(invoke: Invoke, result: ActivityResult) {
        val target = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || target == null) {
            invoke.resolve(JSObject().put("selected", false))
            return
        }
        val args = invoke.parseArgs(SaveFileArgs::class.java)
        Thread {
            try {
                activity.contentResolver.openOutputStream(target, "wt")?.use { output ->
                    File(args.source).inputStream().use { input -> input.copyTo(output) }
                } ?: error("没有写入权限")
                invoke.resolve(JSObject().put("selected", true))
            } catch (error: Exception) {
                invoke.reject(error.message ?: "无法保存文件")
            }
        }.start()
    }

    @ActivityCallback
    fun onOpenFiles(invoke: Invoke, result: ActivityResult) {
        val selection = result.data
        if (result.resultCode != Activity.RESULT_OK || selection == null) {
            invoke.resolve(JSObject().put("selected", false).put("paths", JSONArray()))
            return
        }
        val args = invoke.parseArgs(OpenFilesArgs::class.java)
        Thread {
            try {
                val resolver = activity.contentResolver
                val allowed = args.extensions.map { it.lowercase(Locale.ROOT) }.toSet()
                val paths = JSONArray()
                val base = File(args.staging)
                val budget = 64L * 1024 * 1024 + 128
                val maxFile = if ("zsv" in allowed) budget else 8L * 1024 * 1024
                var remaining = budget

                fun copy(uri: Uri, name: String) {
                    if (name.substringAfterLast('.', "").lowercase(Locale.ROOT) !in allowed) return
                    check(paths.length() < 5000) { "导入文件数量超过 5000 个" }
                    val safeName = name.replace('/', '_').replace('\\', '_').replace('\u0000', '_')
                    val folder = File(base, "%05d".format(Locale.ROOT, paths.length()))
                    check(folder.mkdir()) { "无法暂存导入文件" }
                    val output = File(folder, safeName)
                    resolver.openInputStream(uri)?.use { input ->
                        output.outputStream().use { file ->
                            val buffer = ByteArray(32768)
                            var size = 0L
                            while (true) {
                                val count = input.read(buffer)
                                if (count < 0) break
                                size += count
                                remaining -= count
                                check(size <= maxFile && remaining >= 0) { "导入文件超过大小限制" }
                                file.write(buffer, 0, count)
                            }
                        }
                    } ?: error("文件不可读")
                    paths.put(output.absolutePath)
                }

                if (args.directory) {
                    val tree = selection.data ?: error("未选择目录")
                    fun visit(parent: String, depth: Int) {
                        check(depth <= 20) { "目录层级超过 20 层" }
                        val children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, parent)
                        val names = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE)
                        val entries = resolver.query(children, names, null, null, null)?.use { cursor ->
                            buildList<Triple<String, String, String>> {
                                while (cursor.moveToNext()) {
                                    add(Triple(cursor.getString(0), cursor.getString(1), cursor.getString(2)))
                                }
                            }
                        } ?: error("目录不可读")
                        for ((id, name, mime) in entries.sortedBy { it.second }) {
                            if (mime == Document.MIME_TYPE_DIR) visit(id, depth + 1)
                            else copy(DocumentsContract.buildDocumentUriUsingTree(tree, id), name)
                        }
                    }
                    visit(DocumentsContract.getTreeDocumentId(tree), 0)
                } else {
                    val clip = selection.clipData
                    val uris = if (clip == null) listOfNotNull(selection.data)
                               else (0 until clip.itemCount).map { clip.getItemAt(it).uri }.distinct()
                    for (uri in uris) {
                        val name = resolver.query(uri, arrayOf(Document.COLUMN_DISPLAY_NAME), null, null, null)?.use {
                            if (it.moveToFirst()) it.getString(0) else null
                        } ?: error("无法读取文件名")
                        copy(uri, name)
                    }
                }
                invoke.resolve(JSObject().put("selected", true).put("paths", paths))
            } catch (error: Exception) {
                invoke.reject(error.message ?: "无法读取文件")
            }
        }.start()
    }
}
