package dev.agichaos.reze

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LandscapeStepTest {
    // A phone on its side, in dp.
    private fun beside(shape: Float?) = picturesBeside(shape, width = 740f, room = 200f, frame = 32f, rim = 36f)
    @Test fun treesAndSquareDiagramsGoBesideTheText() { assertTrue(beside(1f)); assertTrue(beside(1.8f)); assertTrue(beside(0.4f)) }
    @Test fun aVeryWideDiagramGoesAboveIt() = assertFalse(beside(8f))
    @Test fun unknownShapesGoBeside() = assertTrue(beside(null))
}
