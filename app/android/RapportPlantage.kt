// Rapport de plantage de l'application Android Scantock.
//
// Quand l'application plante, l'erreur exacte (pile d'appels + journal de
// l'application) est enregistrée sur le téléphone. Au lancement suivant, une
// fenêtre l'affiche avec un bouton « Copier » : l'utilisateur peut la transmettre
// sans câble ni outil de développement (adb).
//
// - Plantage Java/Kotlin : capturé au vol (gestionnaire d'exceptions global).
// - Plantage natif (pilote caméra, bibliothèque C…) : retrouvé au lancement
//   suivant via les « raisons de sortie » du système (Android 11+) et le journal.
//
// Ce fichier est copié dans le projet Android généré par
// scripts/rapport-plantage-android.sh (le paquet est ajusté automatiquement).
package fr.scantock.app

import android.app.Activity
import android.app.ActivityManager
import android.app.AlertDialog
import android.app.ApplicationExitInfo
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Typeface
import android.os.Build
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import java.io.File
import java.io.PrintWriter
import java.io.StringWriter
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

object RapportPlantage {
    private const val FICHIER = "dernier-plantage.txt"
    private const val PREFS = "scantock-plantage"
    private const val CLE_DERNIERE_SORTIE = "derniere_sortie_vue"

    /** À appeler au tout début de `onCreate` : capture les plantages Java/Kotlin. */
    fun installer(activity: Activity) {
        val ctx = activity.applicationContext
        val precedent = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, e ->
            try {
                val pile = StringWriter().also { e.printStackTrace(PrintWriter(it)) }.toString()
                val texte = buildString {
                    append(entete(ctx, "Exception (thread « ${thread.name} »)"))
                    append(pile)
                    append("\n--- Journal de l'application ---\n")
                    append(journal(listOf("-d", "-t", "400", "--pid=${android.os.Process.myPid()}")))
                }
                File(ctx.filesDir, FICHIER).writeText(texte)
            } catch (_: Throwable) {
                // Ne jamais empêcher le traitement normal du plantage.
            }
            precedent?.uncaughtException(thread, e)
        }
    }

    /** À appeler après `super.onCreate` : affiche le rapport du dernier plantage, s'il y en a un. */
    fun afficherSiPresent(activity: Activity) {
        val texte = try {
            lireRapport(activity.applicationContext)
        } catch (_: Throwable) {
            null
        } ?: return
        activity.window.decorView.postDelayed({
            if (!activity.isFinishing) afficher(activity, texte)
        }, 800)
    }

    private fun lireRapport(ctx: Context): String? {
        val fichier = File(ctx.filesDir, FICHIER)
        val java = if (fichier.exists()) fichier.readText().also { fichier.delete() } else null
        // Toujours interroger le système (met à jour la dernière sortie vue), mais un
        // rapport Java capturé au vol est plus précis : il est prioritaire.
        val natif = sortieAnormale(ctx)
        return java ?: natif
    }

    /** Dernière sortie anormale (plantage natif, Java, blocage) non encore signalée — Android 11+. */
    private fun sortieAnormale(ctx: Context): String? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return null
        val am = ctx.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
        val sorties = am.getHistoricalProcessExitReasons(ctx.packageName, 0, 5)
        val prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val dejaVue = prefs.getLong(CLE_DERNIERE_SORTIE, 0L)
        val derniere = sorties.maxByOrNull { it.timestamp } ?: return null
        prefs.edit().putLong(CLE_DERNIERE_SORTIE, derniere.timestamp).apply()
        // Premier lancement après installation : on n'affiche pas un ancien plantage.
        if (dejaVue == 0L) return null
        val anormale = sorties
            .filter { it.timestamp > dejaVue }
            .filter {
                it.reason == ApplicationExitInfo.REASON_CRASH ||
                    it.reason == ApplicationExitInfo.REASON_CRASH_NATIVE ||
                    it.reason == ApplicationExitInfo.REASON_ANR
            }
            .maxByOrNull { it.timestamp } ?: return null
        val raison = when (anormale.reason) {
            ApplicationExitInfo.REASON_CRASH_NATIVE -> "Plantage natif"
            ApplicationExitInfo.REASON_ANR -> "Application bloquée (ANR)"
            else -> "Plantage Java"
        }
        return buildString {
            append(entete(ctx, raison))
            append("Moment : ").append(date(anormale.timestamp)).append('\n')
            append("Description : ").append(anormale.description ?: "-").append('\n')
            append("Signal / statut : ").append(anormale.status).append('\n')
            if (anormale.reason == ApplicationExitInfo.REASON_ANR) {
                try {
                    anormale.traceInputStream?.bufferedReader()?.use { r ->
                        append("\n--- Trace ---\n").append(r.readText().take(20000)).append('\n')
                    }
                } catch (_: Throwable) {
                }
            }
            append("\n--- Journal des plantages ---\n")
            append(journal(listOf("-d", "-b", "crash", "-t", "300")))
            append("\n--- Fin du journal de l'application ---\n")
            append(journal(listOf("-d", "-t", "300")))
        }
    }

    private fun entete(ctx: Context, titre: String): String {
        val version = try {
            ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName
        } catch (_: Throwable) {
            "?"
        }
        return buildString {
            append("=== Scantock — ").append(titre).append(" ===\n")
            append("Version : ").append(version).append('\n')
            append("Appareil : ").append(Build.MANUFACTURER).append(' ').append(Build.MODEL)
            append(" (").append(Build.DEVICE).append(")\n")
            append("Android : ").append(Build.VERSION.RELEASE).append(" (API ").append(Build.VERSION.SDK_INT).append(")\n")
            append("Système : ").append(Build.DISPLAY).append('\n')
            append("Date : ").append(date(System.currentTimeMillis())).append("\n\n")
        }
    }

    /** Lit le journal système de l'application (une application peut lire ses propres lignes). */
    private fun journal(args: List<String>): String = try {
        val p = ProcessBuilder(listOf("logcat") + args).redirectErrorStream(true).start()
        val texte = p.inputStream.bufferedReader().use { it.readText() }
        p.waitFor()
        texte.takeLast(60000).ifBlank { "(vide)\n" }
    } catch (e: Throwable) {
        "(journal indisponible : ${e.message})\n"
    }

    private fun date(ms: Long): String =
        SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.FRANCE).format(Date(ms))

    private fun afficher(activity: Activity, texte: String) {
        val marge = (16 * activity.resources.displayMetrics.density).toInt()
        val vue = TextView(activity).apply {
            text = texte
            setTextIsSelectable(true)
            typeface = Typeface.MONOSPACE
            textSize = 11f
            setPadding(marge, marge, marge, marge)
        }
        val defilement = ScrollView(activity).apply { addView(vue) }
        AlertDialog.Builder(activity)
            .setTitle("Scantock a planté")
            .setMessage(
                "L'application s'est arrêtée la dernière fois. Touchez « Copier » puis " +
                    "envoyez ce rapport au développeur pour qu'il corrige le problème."
            )
            .setView(defilement)
            .setPositiveButton("Copier") { _, _ ->
                val presse = activity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                presse.setPrimaryClip(ClipData.newPlainText("Rapport de plantage Scantock", texte))
                Toast.makeText(activity, "Rapport copié", Toast.LENGTH_SHORT).show()
            }
            .setNegativeButton("Fermer", null)
            .show()
    }
}
