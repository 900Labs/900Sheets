/**
 * Show the most recently started active operation after the busy period lasts
 * long enough to be noticeable. Overlapping operations share that busy period.
 * @param {(label: string) => void} onChange
 * @param {number} [delayMs]
 */
export function createOperationProgress(onChange, delayMs = 200) {
  /** @type {Map<symbol, string>} */
  const active = new Map()
  /** @type {ReturnType<typeof setTimeout> | undefined} */
  let timer
  let visible = false
  let disposed = false
  let currentLabel = ''

  function update() {
    const label = visible ? Array.from(active.values()).at(-1) ?? '' : ''
    if (label !== currentLabel) {
      currentLabel = label
      onChange(label)
    }
  }

  return {
    /** @param {string} label */
    start(label) {
      if (disposed) return () => {}
      const id = Symbol()
      active.set(id, label)
      if (visible) {
        update()
      } else if (timer === undefined) {
        timer = setTimeout(() => {
          timer = undefined
          if (disposed || active.size === 0) return
          visible = true
          update()
        }, delayMs)
      }
      return () => {
        if (!active.delete(id)) return
        if (active.size === 0) {
          clearTimeout(timer)
          timer = undefined
          visible = false
        }
        update()
      }
    },
    dispose() {
      if (disposed) return
      disposed = true
      clearTimeout(timer)
      timer = undefined
      active.clear()
      visible = false
      update()
    },
  }
}
