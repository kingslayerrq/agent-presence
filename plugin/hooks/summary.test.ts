import type { On } from 'claude-code'
import type { Engine } from 'claude-code/testing'
import { expect, mock, test } from 'claude-code/testing'

const PROMPT = { text: 'the login page fails', wait: false, origin: { kind: 'composer' } } as const

/** Stands in for Claude Code, our program and the model. */
function world(on: On, given: { wanted: boolean; limits: number[] }) {
  const clock = mock.clock(on, { now: 1_000_000 })
  const asked: string[] = []
  const shown: { session: string; line: string }[] = []
  on('session.start', (_, e) => ({ cwd: e.cwd }))
  on('session.cwd', () => ({ value: 'C:/work/acme' }))
  on('session.root', () => ({ value: 'C:/work/acme' }))
  on('session.id', () => ({ value: 's1' }))
  on('session.usage', () => ({
    value: {
      startedAt: 0,
      context: {} as never,
      rateLimits: given.limits.map(percentUsed => ({ kind: 'five_hour', percentUsed })),
    },
  }))
  on('prompt.submit', (_, e) => ({ text: e.text }))
  on('tool.call', () => ({ result: {} }))
  on('process.run', (_, e) => {
    if (e.argv[2] === 'show') shown.push(JSON.parse(e.init?.stdin ?? ''))
    const stdout = e.argv[2] === 'wanted' && given.wanted ? 'yes\n' : ''
    const whole = { isStdoutTruncated: false, isStderrTruncated: false }
    return { value: { exitCode: 0, stdout, stderr: '', ...whole } }
  })
  on('model.complete', (_, e) => {
    asked.push(JSON.stringify(e.prompt))
    const usage = { input_tokens: 1, output_tokens: 1 } as never
    return { value: { isAnswered: true, text: 'Fixing the login page', usage, model: 'haiku' } as never }
  })
  return { clock, asked, shown }
}

async function work($: Engine, description: string) {
  await $.tool.call({ tool: 'Bash', command: 'SECRET command', description })
}

test('asks about the prompt and the steps, and hands over the line', async ($, on) => {
  const { clock, asked, shown } = world(on, { wanted: true, limits: [12] })
  await $.prompt.submit(PROMPT)
  await clock.advance(10)
  await work($, 'Read the session code')
  await clock.advance(6_000)

  expect(asked.length).toBe(1)
  expect(asked[0]).toContain('the login page fails')
  expect(asked[0]).toContain('Read the session code')
  expect(asked[0]).not.toContain('SECRET')
  expect(shown).toEqual([{ session: 's1', at: expect.any(Number), line: 'Fixing the login page' }])
})

test('asks at most once a minute', async ($, on) => {
  const { clock, asked } = world(on, { wanted: true, limits: [12] })
  await $.prompt.submit(PROMPT)
  for (let i = 0; i < 24; i++) {
    await clock.advance(5_000)
    await work($, `Step ${i}`)
  }
  expect(asked.length).toBe(2)
})

test('reads nothing while it is switched off', async ($, on) => {
  const { clock, asked, shown } = world(on, { wanted: false, limits: [12] })
  await $.prompt.submit(PROMPT)
  await clock.advance(10)
  await work($, 'Read the session code')
  await clock.advance(120_000)
  expect(asked).toEqual([])
  expect(shown).toEqual([])
})

for (const [name, limits] of [
  ['without a Claude plan', []],
  ['when the plan is nearly used up', [12, 93]],
] as const) {
  test(`spends nothing ${name}`, async ($, on) => {
    const { clock, asked } = world(on, { wanted: true, limits: [...limits] })
    await $.prompt.submit(PROMPT)
    await clock.advance(120_000)
    expect(asked).toEqual([])
  })
}

test('a notification is not something you asked for', async ($, on) => {
  const { clock, asked } = world(on, { wanted: true, limits: [12] })
  await $.prompt.submit({ ...PROMPT, origin: { kind: 'task-notification' } as never })
  await clock.advance(120_000)
  expect(asked).toEqual([])
})
