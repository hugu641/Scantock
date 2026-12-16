package fr.scantock.app

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.core.content.FileProvider
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import org.json.JSONObject

/**
 * Mise à jour de l'application depuis l'application : télécharge l'APK de la
 * dernière release GitHub puis ouvre l'installateur Android (une seule
 * confirmation, sans passer par le navigateur).
 *
 * Exposé à la page sous `window.ScantockMaj`. Seules les adresses de
 * téléchargement des releases du dépôt Scantock sont acceptées.
 */
class MiseAJourApk(private val activite: Activity, private val webView: WebView) {
    private val prefixeAutorise = "https://github.com/hugu641/Scantock/releases/download/"
    @Volatile private var enCours = false

    init {
        // Au lancement : l'APK d'une mise à jour précédente n'a plus rien à faire sur le téléphone.
        try {
            File(activite.cacheDir, "mise-a-jour").deleteRecursively()
        } catch (_: Exception) {
            // sans importance
        }
    }

    /** Informe la page : état « telechargement », « installation », « permission » ou « erreur ». */
    private fun etat(etat: String, valeur: Number = 0, message: String = "") {
        val json = JSONObject().put("etat", etat).put("valeur", valeur).put("message", message)
        activite.runOnUiThread {
            webView.evaluateJavascript("window.__majEtat && window.__majEtat($json)", null)
        }
    }

    @JavascriptInterface
    fun disponible(): Boolean = true

    @JavascriptInterface
    fun installer(adresse: String) {
        if (enCours) return
        if (!adresse.startsWith(prefixeAutorise) || !adresse.endsWith(".apk")) {
            etat("erreur", 0, "Adresse de mise à jour non autorisée")
            return
        }
        // Android demande d'autoriser Scantock à installer des applications (une seule fois).
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !activite.packageManager.canRequestPackageInstalls()) {
            etat("permission")
            val reglage = Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + activite.packageName))
            activite.runOnUiThread { activite.startActivity(reglage) }
            return
        }
        enCours = true
        Thread {
            try {
                val dossier = File(activite.cacheDir, "mise-a-jour").apply { mkdirs() }
                dossier.listFiles()?.forEach { it.delete() }
                val fichier = File(dossier, "scantock.apk")
                var connexion = URL(adresse).openConnection() as HttpURLConnection
                connexion.instanceFollowRedirects = true
                connexion.connectTimeout = 15000
                connexion.readTimeout = 30000
                // GitHub redirige vers un autre hôte : on suit à la main (même protocole https).
                var sauts = 0
                while (connexion.responseCode in 300..399 && sauts++ < 5) {
                    val suite = connexion.getHeaderField("Location") ?: break
                    connexion.disconnect()
                    if (!suite.startsWith("https://")) throw IllegalStateException("Redirection non sécurisée")
                    connexion = URL(suite).openConnection() as HttpURLConnection
                    connexion.connectTimeout = 15000
                    connexion.readTimeout = 30000
                }
                if (connexion.responseCode != 200) throw IllegalStateException("Téléchargement impossible (HTTP ${connexion.responseCode})")
                val total = connexion.contentLengthLong
                var lu = 0L
                var dernier = -1
                connexion.inputStream.use { entree ->
                    fichier.outputStream().use { sortie ->
                        val tampon = ByteArray(64 * 1024)
                        while (true) {
                            val n = entree.read(tampon)
                            if (n < 0) break
                            sortie.write(tampon, 0, n)
                            lu += n
                            if (total > 0) {
                                val pct = (lu * 100 / total).toInt()
                                if (pct != dernier) {
                                    dernier = pct
                                    etat("telechargement", pct)
                                }
                            }
                        }
                    }
                }
                connexion.disconnect()
                if (fichier.length() < 1_000_000) throw IllegalStateException("Fichier téléchargé incomplet")
                etat("installation")
                val uri = FileProvider.getUriForFile(activite, activite.packageName + ".fileprovider", fichier)
                val ouvrir = Intent(Intent.ACTION_VIEW).apply {
                    setDataAndType(uri, "application/vnd.android.package-archive")
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
                }
                activite.runOnUiThread { activite.startActivity(ouvrir) }
            } catch (e: Exception) {
                etat("erreur", 0, e.message ?: e.toString())
            } finally {
                enCours = false
            }
        }.start()
    }
}
