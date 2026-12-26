// The words that a canvas has on it. They have no box of their own, so the page writes down where each one was drawn.

/** Runs before the page. For each canvas, the words of its last picture, in its own pixels. */
export const DRAWN = `(${() => {
  const drawn = (window.__DRAWN__ = new WeakMap())
  const pen = CanvasRenderingContext2D.prototype
  const { clearRect, fillText } = pen
  const width = Object.getOwnPropertyDescriptor(HTMLCanvasElement.prototype, 'width')
  // A new size and a clean surface both start another picture.
  Object.defineProperty(HTMLCanvasElement.prototype, 'width', {
    ...width,
    set(value) {
      drawn.delete(this)
      width.set.call(this, value)
    },
  })
  pen.clearRect = function (x, y, wide, tall) {
    const m = this.getTransform()
    if (wide * m.a >= this.canvas.width - 1 && tall * m.d >= this.canvas.height - 1) drawn.delete(this.canvas)
    return clearRect.call(this, x, y, wide, tall)
  }
  pen.fillText = function (text, x, y, ...most) {
    const [m, ink] = [this.getTransform(), this.measureText(text)]
    const from = m.transformPoint({ x: x - ink.actualBoundingBoxLeft, y: y - ink.actualBoundingBoxAscent })
    const to = m.transformPoint({ x: x + ink.actualBoundingBoxRight, y: y + ink.actualBoundingBoxDescent })
    const list = drawn.get(this.canvas) ?? drawn.set(this.canvas, []).get(this.canvas)
    list.push({ text, left: from.x, top: from.y, right: to.x, bottom: to.y })
    return fillText.call(this, text, x, y, ...most)
  }
}})()`
