package com.greendiary.beats.core

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class UpdateCheckerSemverTest {
    @Test
    fun parsesAndroidAndGenericTagsCleanly() {
        assertArrayEquals(intArrayOf(1, 0, 5), UpdateChecker.parseSemver("android-v1.0.5"))
        assertArrayEquals(intArrayOf(2, 1, 0), UpdateChecker.parseSemver("v2.1.0-beta.1"))
        assertArrayEquals(intArrayOf(1, 0, 4), UpdateChecker.parseSemver("1.0.4"))
    }

    @Test
    fun comparesRemoteNewerAccurately() {
        assertTrue(UpdateChecker.isRemoteNewer("android-v1.0.5", "1.0.4"))
        assertTrue(UpdateChecker.isRemoteNewer("android-v1.1.0", "1.0.9"))
        assertFalse(UpdateChecker.isRemoteNewer("android-v1.0.4", "1.0.4"))
        assertFalse(UpdateChecker.isRemoteNewer("android-v1.0.3", "1.0.4"))
    }

    @Test
    fun extractsPublishedSha256FromReleaseNotes() {
        val digest = "a1b2c3d4e5f60718293a4b5c6d7e8f90123456789abcdef0123456789abcdef0"
        val body = "Beats Android v1.0.4\nAPK SHA-256: `$digest`\n"
        assertEquals(digest.uppercase(), UpdateChecker.extractSha256FromReleaseBody(body))
        assertEquals(null, UpdateChecker.extractSha256FromReleaseBody("No digest here"))
        assertTrue(UpdateChecker.isValidSha256Hex(digest))
        assertFalse(UpdateChecker.isValidSha256Hex(""))
        assertFalse(UpdateChecker.isValidSha256Hex("not-a-sha256"))
    }

    @Test
    fun signerAndVersionCodeChecksEnforceIntegrity() {
        assertTrue(UpdateChecker.isVersionCodeUpgrade(10003L, 10004L))
        assertFalse(UpdateChecker.isVersionCodeUpgrade(10004L, 10004L))
        assertFalse(UpdateChecker.isVersionCodeUpgrade(10004L, 10003L))

        assertTrue(UpdateChecker.signerDigestsMatch(setOf("AA11"), setOf("AA11")))
        assertFalse(UpdateChecker.signerDigestsMatch(setOf("AA11"), setOf("BB22")))
        assertFalse(UpdateChecker.signerDigestsMatch(emptySet(), setOf("AA11")))
    }
}
