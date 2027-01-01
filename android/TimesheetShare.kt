package dev.dioxus.main

import android.content.ClipData
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Typeface
import android.net.Uri
import android.util.Log
import androidx.core.content.FileProvider
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.util.Locale
import kotlin.math.ceil

/**
 * Deterministic, offline PNG poster for the monthly timesheet.
 *
 * Rust sends only labelled timesheet data (never monetary values). This class
 * paints it with the same palette and condensed/mono typography as the app,
 * stores it in the app's private cache and offers that one file through a
 * non-exported FileProvider.
 */
internal object TimesheetShare {
    private const val TAG = "SalaryTimesheetShare"
    private const val WIDTH = 1080f
    private const val DESIGN_WIDTH = 360f
    private const val INK = 0xFFF1F1F3.toInt()
    private const val MUTED = 0xFF9B9BA1.toInt()
    private const val FAINT = 0xFF66666C.toInt()
    private const val ACCENT = 0xFFFF8A1F.toInt()
    private const val ACCENT_SOFT = 0xFFFFAB5C.toInt()
    private const val PANEL = 0xFF101013.toInt()
    private const val CELL_WORK = 0xFF151412.toInt()
    private const val CELL_OFF = 0xFF101013.toInt()
    private const val LINE = 0xFF2B2B32.toInt()
    private const val BG = 0xFF070709.toInt()

    private val displayNormal: Typeface = Typeface.create("sans-serif-condensed", Typeface.NORMAL)
    private val displayBold: Typeface = Typeface.create("sans-serif-condensed", Typeface.BOLD)
    private val monoNormal: Typeface = Typeface.create("monospace", Typeface.NORMAL)
    private val monoBold: Typeface = Typeface.create("monospace", Typeface.BOLD)

    @JvmStatic
    fun share(context: MainActivity, payload: String): Int {
        val target = File(context.cacheDir, "shared")
        var bitmap: Bitmap? = null
        return try {
            val json = JSONObject(payload)
            if (!target.exists() && !target.mkdirs()) return 2
            cleanOld(target)
            val tag = json.optString("file_tag", "month").replace(Regex("[^0-9A-Za-z_-]"), "_")
            val output = File(target, "salary-timesheet-$tag-${System.currentTimeMillis()}.png")
            bitmap = render(json)
            val written = FileOutputStream(output).use { stream ->
                bitmap.compress(Bitmap.CompressFormat.PNG, 100, stream)
            }
            if (!written || output.length() == 0L) return 2
            val uri: Uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", output)
            val send = Intent(Intent.ACTION_SEND).apply {
                type = "image/png"
                putExtra(Intent.EXTRA_STREAM, uri)
                putExtra(Intent.EXTRA_TITLE, json.optString("month_title"))
                clipData = ClipData.newUri(context.contentResolver, "Salary timesheet", uri)
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            val chooser = Intent.createChooser(send, json.optString("share_label", "Share"))
            chooser.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            context.startActivity(chooser)
            0
        } catch (error: Throwable) {
            Log.w(TAG, "Could not share timesheet poster", error)
            2
        } finally {
            bitmap?.recycle()
        }
    }

    private fun cleanOld(directory: File) {
        val cutoff = System.currentTimeMillis() - 24L * 60L * 60L * 1000L
        directory.listFiles()?.forEach { file ->
            if (file.isFile && file.name.startsWith("salary-timesheet-") && file.lastModified() < cutoff) {
                file.delete()
            }
        }
    }

    private fun dp(value: Number): Float = value.toFloat() * WIDTH / DESIGN_WIDTH

    private fun paint(color: Int, typeface: Typeface, sizeDp: Number, mono: Boolean = false): Paint =
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            this.color = color
            this.typeface = typeface
            textSize = dp(sizeDp)
            if (mono) {
                isSubpixelText = true
            }
        }

    private fun chamfer(left: Float, top: Float, right: Float, bottom: Float, cut: Float): Path =
        Path().apply {
            moveTo(left, top)
            lineTo(right - cut, top)
            lineTo(right, top + cut)
            lineTo(right, bottom)
            lineTo(left + cut, bottom)
            lineTo(left, bottom - cut)
            close()
        }

    private fun fit(paint: Paint, text: String, maxWidth: Float) {
        val measured = paint.measureText(text)
        if (measured > maxWidth && measured > 0f) {
            paint.textSize = paint.textSize * maxWidth / measured
        }
    }

    private fun render(json: JSONObject): Bitmap {
        val columns = json.getJSONArray("columns")
        val weekdays = json.optJSONArray("weekdays")
        val leading = json.optInt("leading_blanks", 0).coerceAtLeast(0)
        val cells = leading + columns.length()
        val rows = ((cells + 6) / 7).coerceAtLeast(1)

        val margin = dp(24)
        val gap = dp(3.5)
        val cellHeight = dp(58)
        val contentWidth = WIDTH - 2 * margin
        val cellWidth = (contentWidth - gap * 6) / 7
        val gridTop = dp(150)
        val gridBottom = gridTop + rows * cellHeight + (rows - 1) * gap
        val summaryTop = gridBottom + dp(20)
        val summaryHeight = dp(88)
        val height = ceil(summaryTop + summaryHeight + dp(30)).toInt().coerceAtLeast(dp(520).toInt())

        val bitmap = Bitmap.createBitmap(WIDTH.toInt(), height, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        canvas.drawColor(BG)

        // Brand header: a warm rule, compact wordmark and the month as the
        // dominant title. Everything is painted from the supplied snapshot.
        val accentBar = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = ACCENT }
        canvas.drawRect(margin, dp(24), margin + dp(86), dp(26.2f), accentBar)
        canvas.drawRect(margin, dp(40), margin + dp(4), dp(44), accentBar)
        val brand = paint(MUTED, monoBold, 7.6f, mono = true).apply { letterSpacing = 0.115f }
        canvas.drawText("SALARY / COLLECTOR", margin + dp(10), dp(46), brand)
        val brandRight = paint(FAINT, monoNormal, 7.0f, mono = true).apply {
            textAlign = Paint.Align.RIGHT
            letterSpacing = 0.09f
        }
        canvas.drawText("MONTHLY TIMESHEET", WIDTH - margin, dp(46), brandRight)

        val titlePaint = paint(INK, displayBold, 36f).apply { letterSpacing = 0.045f }
        val title = json.optString("month_title").uppercase(Locale.getDefault())
        fit(titlePaint, title, contentWidth - dp(6))
        canvas.drawText(title, margin, dp(100), titlePaint)

        val rule = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = LINE; strokeWidth = dp(0.8f) }
        canvas.drawLine(margin, dp(116), WIDTH - margin, dp(116), rule)

        val weekdayPaint = paint(MUTED, monoNormal, 8f, mono = true).apply {
            textAlign = Paint.Align.CENTER
            letterSpacing = 0.045f
        }
        for (column in 0 until 7) {
            val label = if (weekdays != null && column < weekdays.length()) weekdays.optString(column) else ""
            val center = margin + column * (cellWidth + gap) + cellWidth / 2f
            canvas.drawText(label.uppercase(Locale.getDefault()), center, dp(138), weekdayPaint)
        }

        val fillWorking = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL; color = CELL_WORK }
        val fillOff = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL; color = CELL_OFF }
        val strokeWorking = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = dp(0.8f)
            color = Color.argb(105, 255, 138, 31)
        }
        val strokeOff = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = dp(0.75f)
            color = LINE
        }

        for (index in 0 until columns.length()) {
            val entry = columns.getJSONObject(index)
            val position = leading + index
            val row = position / 7
            val column = position % 7
            val left = margin + column * (cellWidth + gap)
            val top = gridTop + row * (cellHeight + gap)
            val right = left + cellWidth
            val bottom = top + cellHeight
            val working = entry.optBoolean("working", false)
            val path = chamfer(left, top, right, bottom, dp(4))
            canvas.drawPath(path, if (working) fillWorking else fillOff)
            canvas.drawPath(path, if (working) strokeWorking else strokeOff)

            val hours = entry.optString("hours", "")
            val overtime = entry.optString("overtime", "")
            val hasHours = hours.isNotEmpty()
            val hasOvertime = overtime.isNotEmpty()
            val center = left + cellWidth / 2f
            val dayPaint = paint(if (working) ACCENT else MUTED, displayBold, 16f).apply { textAlign = Paint.Align.CENTER }
            val dayBaseline = when {
                hasHours && hasOvertime -> top + dp(19)
                hasHours || hasOvertime -> top + dp(23)
                else -> top + cellHeight / 2f + dp(5.7f)
            }
            canvas.drawText(entry.optInt("day").toString(), center, dayBaseline, dayPaint)
            if (hasHours) {
                val hoursPaint = paint(if (working) ACCENT_SOFT else MUTED, monoNormal, 7.8f, mono = true).apply {
                    textAlign = Paint.Align.CENTER
                }
                fit(hoursPaint, hours, cellWidth - dp(5))
                canvas.drawText(hours, center, top + dp(36), hoursPaint)
            }
            if (hasOvertime) {
                val otPaint = paint(INK, monoNormal, 7.8f, mono = true).apply { textAlign = Paint.Align.CENTER }
                fit(otPaint, overtime, cellWidth - dp(5))
                val baseline = if (hasHours) top + dp(48.5f) else top + dp(40)
                canvas.drawText(overtime, center, baseline, otPaint)
            }
        }

        // Two fixed summary rows, matching the window footer.
        val summaryPath = chamfer(margin, summaryTop, WIDTH - margin, summaryTop + summaryHeight, dp(10))
        canvas.drawPath(summaryPath, Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL; color = PANEL })
        canvas.drawPath(summaryPath, Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE; strokeWidth = dp(0.9f); color = LINE
        })
        canvas.drawRect(margin, summaryTop, margin + dp(58), summaryTop + dp(2), accentBar)
        canvas.drawLine(margin + dp(12), summaryTop + dp(44), WIDTH - margin - dp(12), summaryTop + dp(44), rule)

        val labelPaint = paint(MUTED, displayBold, 10.5f).apply { letterSpacing = 0.11f }
        val valuePaint = paint(INK, monoBold, 15.5f, mono = true).apply { textAlign = Paint.Align.RIGHT }
        val marker = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = ACCENT }
        val labels = arrayOf(
            json.optString("work_label").uppercase(Locale.getDefault()),
            json.optString("overtime_label").uppercase(Locale.getDefault()),
        )
        val values = arrayOf(json.optString("work_total"), json.optString("overtime_total"))
        for (row in 0 until 2) {
            val baseline = summaryTop + dp(28) + row * dp(44)
            canvas.drawRect(margin + dp(12), baseline - dp(7.2f), margin + dp(15), baseline - dp(4.2f), marker)
            canvas.drawText(labels[row], margin + dp(21), baseline, labelPaint)
            fit(valuePaint, values[row], contentWidth * 0.53f)
            canvas.drawText(values[row], WIDTH - margin - dp(12), baseline + dp(0.5f), valuePaint)
        }
        return bitmap
    }
}
