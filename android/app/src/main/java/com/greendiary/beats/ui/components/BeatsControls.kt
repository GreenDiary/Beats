package com.greendiary.beats.ui.components

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.greendiary.beats.ui.theme.BeatsColors

/**
 * True borderless full-screen Obsidian #121212 surface with smooth radial cover-art ambient wash
 * extending edge-to-edge behind the status bar (zero top, bottom, or lateral card borders).
 */
@Composable
fun AmbientObsidianSurface(
    ambientColor: Color,
    modifier: Modifier = Modifier,
    content: @Composable BoxScope.() -> Unit,
) {
    val animatedAmbient by animateColorAsState(
        targetValue = ambientColor,
        animationSpec = tween(durationMillis = 420),
        label = "ambientSurface",
    )
    Box(
        modifier = modifier
            .fillMaxSize()
            .background(BeatsColors.Obsidian)
            .background(
                Brush.radialGradient(
                    colorStops = arrayOf(
                        0.0f to animatedAmbient.copy(alpha = 0.56f),
                        0.44f to animatedAmbient.copy(alpha = 0.16f),
                        0.72f to Color.Transparent,
                    ),
                    center = Offset(540f, 0f),
                    radius = 960f,
                )
            ),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding(),
            content = content,
        )
    }
}

/**
 * High-contrast pill button. Active state is Chalk White (#FFFFFF) with Void Black (#000000) text.
 */
@Composable
fun BeatsPill(
    label: String,
    selected: Boolean = false,
    small: Boolean = false,
    textColorOverride: Color? = null,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val bg = if (selected) BeatsColors.Chalk else BeatsColors.PillInactive
    val fg = textColorOverride ?: if (selected) BeatsColors.VoidBlack else BeatsColors.ChalkSoft
    Box(
        modifier = modifier
            .clip(RoundedCornerShape(999.dp))
            .background(bg)
            .clickable(onClick = onClick)
            .padding(
                horizontal = if (small) 12.dp else 15.dp,
                vertical = if (small) 6.dp else 7.dp,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            color = fg,
            fontSize = if (small) 12.5.sp else 13.5.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
        )
    }
}

/**
 * Sleek 44x24dp toggle pill.
 */
@Composable
fun BeatsTogglePill(
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
) {
    val bg by animateColorAsState(
        targetValue = if (checked) BeatsColors.SignalGreen else BeatsColors.ToggleOff,
        animationSpec = tween(150),
        label = "toggleBg",
    )
    val thumbOffset by animateDpAsState(
        targetValue = if (checked) 23.dp else 3.dp,
        animationSpec = tween(150),
        label = "toggleThumb",
    )
    Box(
        modifier = modifier
            .width(44.dp)
            .height(24.dp)
            .clip(RoundedCornerShape(999.dp))
            .background(bg)
            .clickable { onCheckedChange(!checked) },
    ) {
        Box(
            modifier = Modifier
                .offset(x = thumbOffset, y = 3.dp)
                .size(18.dp)
                .clip(CircleShape)
                .background(BeatsColors.Chalk),
        )
    }
}

/**
 * Sleek 4dp thin scrubber / slider with 14dp circular thumb and smooth drag/tap response.
 */
@Composable
fun BeatsSlimSlider(
    value: Float,
    valueRange: ClosedFloatingPointRange<Float> = 0f..1f,
    onValueChange: (Float) -> Unit,
    onValueChangeFinished: (() -> Unit)? = null,
    modifier: Modifier = Modifier,
    activeColor: Color = BeatsColors.Chalk,
    inactiveColor: Color = Color(0x38FFFFFF),
) {
    var widthPx by remember { mutableFloatStateOf(1f) }
    val span = (valueRange.endInclusive - valueRange.start).coerceAtLeast(0.0001f)
    val fraction = ((value - valueRange.start) / span).coerceIn(0f, 1f)

    Box(
        modifier = modifier
            .height(32.dp)
            .onSizeChanged { widthPx = it.width.toFloat().coerceAtLeast(1f) }
            .pointerInput(valueRange) {
                detectTapGestures { offset ->
                    val f = (offset.x / widthPx).coerceIn(0f, 1f)
                    onValueChange(valueRange.start + f * span)
                    onValueChangeFinished?.invoke()
                }
            }
            .pointerInput(valueRange) {
                detectHorizontalDragGestures(
                    onDragEnd = { onValueChangeFinished?.invoke() },
                    onDragCancel = { onValueChangeFinished?.invoke() },
                    onHorizontalDrag = { change, _ ->
                        change.consume()
                        val f = (change.position.x / widthPx).coerceIn(0f, 1f)
                        onValueChange(valueRange.start + f * span)
                    },
                )
            },
        contentAlignment = Alignment.Center,
    ) {
        Canvas(modifier = Modifier.fillMaxWidth().height(18.dp)) {
            val cy = size.height / 2f
            val trackH = 4.dp.toPx()
            val thumbR = 6.5.dp.toPx()
            val usableW = (size.width - thumbR * 2f).coerceAtLeast(1f)
            val thumbX = thumbR + fraction * usableW

            drawRoundRect(
                color = inactiveColor,
                topLeft = Offset(0f, cy - trackH / 2f),
                size = Size(size.width, trackH),
                cornerRadius = CornerRadius(trackH / 2f, trackH / 2f),
            )
            drawRoundRect(
                color = activeColor,
                topLeft = Offset(0f, cy - trackH / 2f),
                size = Size(thumbX, trackH),
                cornerRadius = CornerRadius(trackH / 2f, trackH / 2f),
            )
            drawCircle(
                color = BeatsColors.Chalk,
                radius = thumbR,
                center = Offset(thumbX, cy),
            )
        }
    }
}

/**
 * Pill-shaped dark translucent search box.
 */
@Composable
fun BeatsSearchBox(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    focusRequester: FocusRequester? = null,
    canFocus: Boolean = true,
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(999.dp))
            .background(BeatsColors.SearchBoxBg)
            .border(1.dp, Color(0x17FFFFFF), RoundedCornerShape(999.dp))
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            imageVector = Icons.Rounded.Search,
            contentDescription = null,
            tint = BeatsColors.Ash,
            modifier = Modifier.size(18.dp),
        )
        Spacer(Modifier.width(10.dp))
        Box(modifier = Modifier.weight(1f)) {
            if (value.isEmpty()) {
                Text(
                    text = placeholder,
                    color = BeatsColors.Ash,
                    fontSize = 15.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            BasicTextField(
                value = value,
                onValueChange = onValueChange,
                singleLine = true,
                textStyle = TextStyle(
                    color = BeatsColors.Chalk,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.Normal,
                ),
                cursorBrush = SolidColor(BeatsColors.SignalGreen),
                modifier = Modifier
                    .fillMaxWidth()
                    .focusProperties { this.canFocus = canFocus }
                    .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier),
            )
        }
        if (value.isNotEmpty()) {
            Icon(
                imageVector = Icons.Rounded.Close,
                contentDescription = "Clear",
                tint = BeatsColors.Ash,
                modifier = Modifier
                    .size(18.dp)
                    .clickable { onValueChange("") },
            )
        }
    }
}

/**
 * Screen-aware, zero-overlap floating toast pill:
 * - On NowPlayingSheet: docks cleanly inside the empty bottom center bay between the Sleep Timer
 *   (left) and Queue (right) icons, leaving 18dp vertical clearance below Play/Pause and 12dp
 *   horizontal clearance on both sides.
 * - On main tabs: floats 12dp above MiniPlayerBar + BeatsBottomNav (or 12dp above BeatsBottomNav
 *   when no track is active), always respecting system navigation bar insets.
 */
@Composable
fun BeatsToastBanner(
    message: String?,
    isNowPlayingOpen: Boolean,
    hasMiniPlayer: Boolean,
    modifier: Modifier = Modifier,
) {
    val chromeBottom = LocalBottomChromePadding.current
    val useMeasuredChrome = !isNowPlayingOpen && chromeBottom > 0.dp
    val bottomPadding = when {
        isNowPlayingOpen -> 14.dp
        useMeasuredChrome -> chromeBottom + 12.dp
        hasMiniPlayer -> 148.dp
        else -> 80.dp
    }
    val horizontalPadding = if (isNowPlayingOpen) 76.dp else 20.dp

    AnimatedVisibility(
        visible = message != null,
        enter = fadeIn(tween(180)) + slideInVertically(tween(200)) { it / 2 },
        exit = fadeOut(tween(180)) + slideOutVertically(tween(200)) { it / 2 },
        modifier = modifier
            .then(if (useMeasuredChrome) Modifier else Modifier.navigationBarsPadding())
            .padding(bottom = bottomPadding, start = horizontalPadding, end = horizontalPadding),
    ) {
        val text = message.orEmpty()
        if (text.isNotEmpty()) {
            Box(
                modifier = Modifier
                    .clip(RoundedCornerShape(999.dp))
                    .background(Color(0xF21A1A1D))
                    .border(1.dp, Color(0x28FFFFFF), RoundedCornerShape(999.dp))
                    .padding(horizontal = 15.dp, vertical = 7.dp),
            ) {
                Text(
                    text = text,
                    color = BeatsColors.Chalk,
                    fontSize = 12.5.sp,
                    fontWeight = FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}
