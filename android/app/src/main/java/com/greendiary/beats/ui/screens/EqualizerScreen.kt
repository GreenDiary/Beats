package com.greendiary.beats.ui.screens

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.core.BeatsCoreHolder
import com.greendiary.beats.ui.components.BeatsPill
import com.greendiary.beats.ui.components.BeatsSlimSlider
import com.greendiary.beats.ui.components.BeatsTogglePill
import com.greendiary.beats.ui.theme.BeatsColors
import kotlin.math.roundToInt

private val EqFreqLabels = listOf("31", "62", "125", "250", "500", "1K", "2K", "4K", "8K", "16K")

/**
 * 10-Band Parametric EQ matching `renderEqContent()` in Beats_for_Android_UI_Design_Kit.html:
 * - Enable toggle + Reset Flat pill
 * - Pinned smooth Cubic Bezier frequency response curve (#08080A box)
 * - 14 Preset pills
 * - Horizontally scrollable 46dp per-band vertical fader columns (zero clipping!)
 * - Side-by-side Preamp & Bass Boost cards with sleek white sliders
 */
@Composable
fun EqualizerContent(modifier: Modifier = Modifier) {
    val eq by BeatsCoreHolder.eqState.collectAsState()
    val state = eq ?: return
    val presets = remember { BeatsCoreHolder.core.listEqPresets() }

    Column(modifier = modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(top = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                BeatsTogglePill(
                    checked = state.enabled,
                    onCheckedChange = {
                        BeatsCoreHolder.core.setEqEnabled(it)
                        BeatsCoreHolder.refreshEqAndSettings()
                    },
                )
                Text(
                    text = "Enable 10-Band EQ",
                    color = BeatsColors.Chalk,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }
            BeatsPill(
                label = "Reset Flat",
                small = true,
                onClick = {
                    BeatsCoreHolder.core.resetEqFlat()
                    BeatsCoreHolder.refreshEqAndSettings()
                },
            )
        }

        Spacer(Modifier.height(10.dp))

        // Pinned 10-band smooth frequency response curve
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(12.dp))
                .background(BeatsColors.EqGraphBg)
                .border(1.dp, BeatsColors.Hairline, RoundedCornerShape(12.dp))
                .padding(10.dp),
        ) {
            Box(modifier = Modifier.fillMaxWidth().height(82.dp)) {
                Text(
                    text = "+12 dB",
                    color = Color(0xFF777777),
                    fontSize = 8.sp,
                    modifier = Modifier.align(Alignment.TopStart),
                )
                Text(
                    text = "-12 dB",
                    color = Color(0xFF777777),
                    fontSize = 8.sp,
                    modifier = Modifier.align(Alignment.BottomStart),
                )
                Canvas(modifier = Modifier.fillMaxSize()) {
                    val bands = state.bandsDb
                    if (bands.size < 2) return@Canvas
                    val padX = 10.dp.toPx()
                    val padY = 10.dp.toPx()
                    val midY = size.height / 2f
                    val usableW = (size.width - padX * 2f).coerceAtLeast(1f)
                    val halfH = ((size.height - padY * 2f) / 2f).coerceAtLeast(1f)

                    // Dashed 0 dB centerline
                    drawLine(
                        color = Color(0x24FFFFFF),
                        start = Offset(padX, midY),
                        end = Offset(size.width - padX, midY),
                        strokeWidth = 1.dp.toPx(),
                        pathEffect = PathEffect.dashPathEffect(floatArrayOf(6f, 6f)),
                    )

                    val pts = bands.mapIndexed { i, db ->
                        val x = padX + (i.toFloat() / (bands.size - 1)) * usableW
                        val y = midY - (db.coerceIn(-12f, 12f) / 12f) * halfH
                        Offset(x, y)
                    }

                    val strokePath = Path().apply {
                        moveTo(pts.first().x, pts.first().y)
                        for (i in 0 until pts.size - 1) {
                            val p0 = pts[i]
                            val p1 = pts[i + 1]
                            val cx = (p0.x + p1.x) / 2f
                            cubicTo(cx, p0.y, cx, p1.y, p1.x, p1.y)
                        }
                    }

                    val fillPath = Path().apply {
                        addPath(strokePath)
                        lineTo(pts.last().x, midY)
                        lineTo(pts.first().x, midY)
                        close()
                    }

                    drawPath(
                        path = fillPath,
                        color = if (state.enabled) Color(0x241ED760) else Color(0x0DFFFFFF),
                    )
                    drawPath(
                        path = strokePath,
                        color = if (state.enabled) BeatsColors.Chalk else Color(0xFF666666),
                        style = Stroke(width = 2.dp.toPx(), cap = StrokeCap.Round),
                    )
                }
            }
        }

        Spacer(Modifier.height(10.dp))

        // 14 Preset pills
        LazyRow(horizontalArrangement = Arrangement.spacedBy(7.dp)) {
            items(presets) { preset ->
                BeatsPill(
                    label = preset,
                    selected = state.presetName.equals(preset, ignoreCase = true),
                    small = true,
                    onClick = {
                        BeatsCoreHolder.core.applyEqPreset(preset)
                        BeatsCoreHolder.refreshEqAndSettings()
                    },
                )
            }
        }

        Spacer(Modifier.height(10.dp))

        Row(
            modifier = Modifier.fillMaxWidth().padding(bottom = 6.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text("46dp per-band touch columns", color = BeatsColors.AshDim, fontSize = 10.5.sp)
            Text("Swipe bands ↔", color = BeatsColors.AshDim, fontSize = 10.5.sp)
        }

        // Horizontally scrollable 46dp vertical band columns (ALL 10 bands!)
        LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            itemsIndexed(state.bandsDb) { idx, db ->
                EqBandColumn(
                    freqLabel = EqFreqLabels.getOrElse(idx) { "${idx + 1}" },
                    gainDb = db,
                    enabled = state.enabled,
                    onGainChange = { newDb ->
                        BeatsCoreHolder.core.setEqBand(idx.toUInt(), newDb)
                        BeatsCoreHolder.refreshEqAndSettings()
                    },
                )
            }
        }

        Spacer(Modifier.height(10.dp))

        // Compact 2-column Preamp & Bass Boost cards
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Column(
                modifier = Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(10.dp))
                    .background(Color(0x0AFFFFFF))
                    .padding(horizontal = 10.dp, vertical = 8.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text("Preamp", color = BeatsColors.Ash, fontSize = 11.sp)
                    Text(
                        text = "${if (state.preampDb >= 0f) "+" else ""}${state.preampDb.roundToInt()} dB",
                        color = BeatsColors.ChalkSoft,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
                BeatsSlimSlider(
                    value = state.preampDb,
                    valueRange = -12f..12f,
                    onValueChange = {
                        BeatsCoreHolder.core.setPreampDb(it.roundToInt().toFloat())
                        BeatsCoreHolder.refreshEqAndSettings()
                    },
                )
            }
            Column(
                modifier = Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(10.dp))
                    .background(Color(0x0AFFFFFF))
                    .padding(horizontal = 10.dp, vertical = 8.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text("Bass Boost", color = BeatsColors.Ash, fontSize = 11.sp)
                    Text(
                        text = "${state.bassBoostPct.roundToInt()}%",
                        color = BeatsColors.ChalkSoft,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
                BeatsSlimSlider(
                    value = state.bassBoostPct,
                    valueRange = 0f..100f,
                    onValueChange = {
                        BeatsCoreHolder.core.setBassBoostPct(it.roundToInt().toFloat())
                        BeatsCoreHolder.refreshEqAndSettings()
                    },
                )
            }
        }
    }
}

@Composable
private fun EqBandColumn(
    freqLabel: String,
    gainDb: Float,
    enabled: Boolean,
    onGainChange: (Float) -> Unit,
) {
    var heightPx by remember { mutableFloatStateOf(1f) }
    val dbInt = gainDb.roundToInt().coerceIn(-12, 12)
    val dbLabel = if (dbInt > 0) "+$dbInt" else "$dbInt"

    Column(
        modifier = Modifier
            .width(46.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(Color(0x09FFFFFF))
            .border(1.dp, BeatsColors.SurfaceBorder, RoundedCornerShape(10.dp))
            .padding(vertical = 8.dp, horizontal = 2.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(
            text = dbLabel,
            color = BeatsColors.ChalkSoft,
            fontSize = 10.sp,
            fontWeight = FontWeight.SemiBold,
        )
        Box(
            modifier = Modifier
                .width(42.dp)
                .height(102.dp)
                .onSizeChanged { heightPx = it.height.toFloat().coerceAtLeast(1f) }
                .pointerInput(enabled) {
                    detectTapGestures { offset ->
                        val norm = (1f - (offset.y / heightPx)).coerceIn(0f, 1f)
                        val db = (-12f + norm * 24f).roundToInt().toFloat()
                        onGainChange(db)
                    }
                }
                .pointerInput(enabled) {
                    detectVerticalDragGestures { change, _ ->
                        change.consume()
                        val norm = (1f - (change.position.y / heightPx)).coerceIn(0f, 1f)
                        val db = (-12f + norm * 24f).roundToInt().toFloat()
                        onGainChange(db)
                    }
                },
            contentAlignment = Alignment.Center,
        ) {
            Canvas(modifier = Modifier.fillMaxSize()) {
                val cx = size.width / 2f
                val cy = size.height / 2f
                val pad = 8.dp.toPx()
                val usableH = (size.height - pad * 2f).coerceAtLeast(1f)
                val trackW = 4.dp.toPx()
                val norm = ((gainDb.coerceIn(-12f, 12f) + 12f) / 24f)
                val thumbY = size.height - pad - norm * usableH

                // 0 dB horizontal hairline
                drawLine(
                    color = BeatsColors.HairlineStrong,
                    start = Offset(6.dp.toPx(), cy),
                    end = Offset(size.width - 6.dp.toPx(), cy),
                    strokeWidth = 1.dp.toPx(),
                )
                // Vertical track background
                drawRoundRect(
                    color = Color(0x28FFFFFF),
                    topLeft = Offset(cx - trackW / 2f, pad),
                    size = Size(trackW, usableH),
                    cornerRadius = CornerRadius(trackW / 2f, trackW / 2f),
                )
                // Active fill from 0 dB center to thumb
                val topFill = minOf(cy, thumbY)
                val fillH = kotlin.math.abs(thumbY - cy)
                if (fillH > 0.5f) {
                    drawRoundRect(
                        color = if (enabled) BeatsColors.Chalk else BeatsColors.AshDim,
                        topLeft = Offset(cx - trackW / 2f, topFill),
                        size = Size(trackW, fillH),
                        cornerRadius = CornerRadius(trackW / 2f, trackW / 2f),
                    )
                }
                // Crisp circular thumb
                drawCircle(
                    color = if (enabled) BeatsColors.Chalk else BeatsColors.Ash,
                    radius = 6.dp.toPx(),
                    center = Offset(cx, thumbY),
                )
            }
        }
        Text(
            text = freqLabel,
            color = BeatsColors.Ash,
            fontSize = 10.sp,
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EqualizerBottomSheet(onDismiss: () -> Unit) {
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        containerColor = BeatsColors.SheetBg,
        contentColor = BeatsColors.Chalk,
        shape = RoundedCornerShape(topStart = 22.dp, topEnd = 22.dp),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp)
                .padding(bottom = 26.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "10-Band Parametric EQ",
                    color = BeatsColors.Chalk,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.Bold,
                )
                BeatsPill(label = "Done", small = true, onClick = onDismiss)
            }
            EqualizerContent()
        }
    }
}
