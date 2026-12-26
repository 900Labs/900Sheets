import assert from 'node:assert/strict'
import test from 'node:test'
import { createOperationProgress } from '../../src/lib/utils/operationProgress.js'

// The controller needs just one timeout. Advance it without sleeping or
// depending on Node's experimental timer mocks.
function progressClock(t) {
  let pending
  t.mock.method(globalThis, 'setTimeout', (callback, delay) => {
    assert.equal(pending, undefined, 'overlapping work must reuse the timer')
    pending = { callback, delay }
    return pending
  })
  t.mock.method(globalThis, 'clearTimeout', (id) => {
    if (pending === id) pending = undefined
  })
  return (elapsed) => {
    if (!pending) return
    pending.delay -= elapsed
    if (pending.delay > 0) return
    const { callback } = pending
    pending = undefined
    callback()
  }
}

test('quick operations never show progress', (t) => {
  const tick = progressClock(t)
  const changes = []
  const progress = createOperationProgress((label) => changes.push(label))
  const finish = progress.start('Saving')
  tick(199)
  finish()
  tick(1000)
  assert.deepEqual(changes, [])
})

test('long operations show after the delay and clear once', (t) => {
  const tick = progressClock(t)
  const changes = []
  const progress = createOperationProgress((label) => changes.push(label), 50)
  const finish = progress.start('Saving')
  tick(49)
  assert.deepEqual(changes, [])
  assert.deepEqual(changes, [])
  tick(1)
  finish()
  finish()
  assert.deepEqual(changes, ['Saving', ''])
})

test('overlapping operations retain a current label until all finish', (t) => {
  const tick = progressClock(t)
  const changes = []
  const progress = createOperationProgress((label) => changes.push(label))
  const finishFirst = progress.start('Opening')
  tick(100)
  const finishSecond = progress.start('Saving')
  tick(100)
  finishSecond()
  const finishThird = progress.start('Exporting')
  finishFirst()
  finishThird()
  assert.deepEqual(changes, ['Saving', 'Opening', 'Exporting', ''])
})

test('disposal cancels pending work and clears visible progress', (t) => {
  const tick = progressClock(t)
  const changes = []
  const pending = createOperationProgress((label) => changes.push(label))
  const finishPending = pending.start('Opening')
  pending.dispose()
  finishPending()
  tick(200)
  const visible = createOperationProgress((label) => changes.push(label))
  const finishVisible = visible.start('Saving')
  tick(200)
  visible.dispose()
  visible.dispose()
  finishVisible()
  visible.start('Ignored')()
  tick(200)
  assert.deepEqual(changes, ['Saving', ''])
})
