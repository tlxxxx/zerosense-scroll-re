package cn.zerosensescroll.writer

import android.accounts.Account
import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import androidx.activity.result.ActivityResult
import androidx.activity.result.IntentSenderRequest
import com.google.android.gms.auth.api.identity.AuthorizationRequest
import com.google.android.gms.auth.api.identity.AuthorizationResult
import com.google.android.gms.auth.api.identity.Identity
import com.google.android.gms.auth.api.identity.RevokeAccessRequest
import com.google.android.gms.common.api.Scope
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

@InvokeArg
class WriteBackupArgs {
    lateinit var source: String
    lateinit var filename: String
    lateinit var mime: String
    lateinit var destination: String
}

@InvokeArg
class BrowserArgs {
    lateinit var url: String
}

@InvokeArg
class GoogleAuthArgs {
    lateinit var scope: String
    var email: String? = null
    var interactive = false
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

    @Command
    fun chooseBackup(invoke: Invoke) {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).addFlags(
            Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
                Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION
        )
        launch(invoke, intent, "onBackupDirectory")
    }

    @ActivityCallback
    fun onBackupDirectory(invoke: Invoke, result: ActivityResult) {
        val target = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || target == null) {
            invoke.resolve(JSObject())
            return
        }
        Thread {
            try {
                val resolver = activity.contentResolver
                val flags = (result.data?.flags ?: 0) and
                    (Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                check(flags and Intent.FLAG_GRANT_WRITE_URI_PERMISSION != 0) { "备份目录不可写" }
                val id = DocumentsContract.getTreeDocumentId(target)
                val directory = DocumentsContract.buildDocumentUriUsingTree(target, id)
                val columns = arrayOf(Document.COLUMN_DISPLAY_NAME, Document.COLUMN_FLAGS)
                val label = resolver.query(directory, columns, null, null, null)?.use {
                    check(it.moveToFirst() && it.getInt(1) and Document.FLAG_DIR_SUPPORTS_CREATE != 0) {
                        "备份目录不可写"
                    }
                    it.getString(0) ?: id
                } ?: error("备份目录不可用")
                resolver.takePersistableUriPermission(target, flags)
                invoke.resolve(JSObject().put("directory",
                    JSObject().put("label", label).put("destination", target.toString())))
            } catch (error: Exception) {
                invoke.reject(error.message ?: "无法保存备份目录")
            }
        }.start()
    }

    @Command
    fun writeBackup(invoke: Invoke) {
        val args = invoke.parseArgs(WriteBackupArgs::class.java)
        Thread {
            val resolver = activity.contentResolver
            var file: Uri? = null
            try {
                val tree = Uri.parse(args.destination)
                check(resolver.persistedUriPermissions.any { it.uri == tree && it.isWritePermission }) {
                    "备份目录权限已失效，请重新选择"
                }
                val directory = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
                val target = DocumentsContract.createDocument(resolver, directory, args.mime, args.filename)
                    ?: error("无法创建备份文件")
                file = target
                resolver.openOutputStream(target, "wt")?.use { output ->
                    File(args.source).inputStream().use { input -> input.copyTo(output) }
                } ?: error("无法写入备份文件")
                val name = resolver.query(target, arrayOf(Document.COLUMN_DISPLAY_NAME), null, null, null)?.use {
                    if (it.moveToFirst()) it.getString(0) else null
                }
                invoke.resolve(JSObject().put("filename", name ?: args.filename))
            } catch (error: Exception) {
                file?.let { runCatching { DocumentsContract.deleteDocument(resolver, it) } }
                invoke.reject(error.message ?: "无法保存备份文件")
            }
        }.start()
    }

    @Command
    fun openBrowser(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(BrowserArgs::class.java)
            activity.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(args.url)).addCategory(Intent.CATEGORY_BROWSABLE))
            invoke.resolve()
        } catch (_: Exception) {
            invoke.reject("无法打开系统浏览器")
        }
    }

    @Command
    fun googleAuthorize(invoke: Invoke) {
        val args = invoke.parseArgs(GoogleAuthArgs::class.java)
        val client = Identity.getAuthorizationClient(activity)
        val scopes = listOf(Scope(args.scope))
        val request = AuthorizationRequest.builder().setRequestedScopes(scopes)
        args.email?.let { request.setAccount(Account(it, "com.google")) }

        fun respond(result: AuthorizationResult) {
            val token = result.accessToken
            if (token.isNullOrEmpty() || !result.grantedScopes.contains(args.scope)) {
                invoke.reject("Google 云端硬盘授权未完成")
            } else {
                invoke.resolve(JSObject().put("token", token))
            }
        }

        client.authorize(request.build())
            .addOnSuccessListener { result ->
                if (!result.hasResolution()) {
                    respond(result)
                } else if (!args.interactive) {
                    invoke.reject("Google 授权已过期，请重新登录")
                } else {
                    try {
                        val pending = result.pendingIntent ?: error("Google 登录界面不可用")
                        (activity as MainActivity).launchGoogleAuthorization(IntentSenderRequest.Builder(pending).build()) { response ->
                            val data = response.data
                            if (response.resultCode != Activity.RESULT_OK || data == null) {
                                invoke.reject("Google 授权已取消")
                            } else {
                                try {
                                    respond(client.getAuthorizationResultFromIntent(data))
                                } catch (_: Exception) {
                                    invoke.reject("Google 授权失败")
                                }
                            }
                        }
                    } catch (_: Exception) {
                        invoke.reject("无法打开 Google 登录界面")
                    }
                }
            }.addOnFailureListener { invoke.reject("Google 授权不可用，请检查 Google Play 服务和应用授权配置") }
    }

    @Command
    fun googleRevoke(invoke: Invoke) {
        val args = invoke.parseArgs(GoogleAuthArgs::class.java)
        val request = RevokeAccessRequest.builder().setScopes(listOf(Scope(args.scope)))
        args.email?.let { request.setAccount(Account(it, "com.google")) }
        Identity.getAuthorizationClient(activity).revokeAccess(request.build())
            .addOnSuccessListener { invoke.resolve() }
            .addOnFailureListener { invoke.reject("无法撤销 Google 授权") }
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
