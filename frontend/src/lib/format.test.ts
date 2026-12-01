import { describe, expect, it } from 'vitest'
import { bytes, compact, countryFlag, duration, integer, parseOptionalInt, percent, UNKNOWN } from './format'

describe('format', () => {
  it('renders unknown values as a placeholder, never as zero', () => {
    expect(compact(null)).toBe(UNKNOWN)
    expect(integer(undefined)).toBe(UNKNOWN)
    expect(percent(null)).toBe(UNKNOWN)
    expect(duration(null)).toBe(UNKNOWN)
    expect(compact(0)).toBe('0')
  })

  it('formats compact numbers', () => {
    expect(compact(1_234_567)).toBe('1.2M')
    expect(compact(15_214)).toBe('15.2K')
  })

  it('formats durations', () => {
    expect(duration(59)).toBe('0:59')
    expect(duration(3_725)).toBe('1:02:05')
  })

  it('parses optional integers with suffixes', () => {
    expect(parseOptionalInt('')).toBeNull()
    expect(parseOptionalInt('10k')).toBe(10_000)
    expect(parseOptionalInt('1.5M')).toBe(1_500_000)
    expect(parseOptionalInt('1,000')).toBe(1000)
    expect(parseOptionalInt('abc')).toBeNull()
  })

  it('formats bytes and flags', () => {
    expect(bytes(1536)).toBe('1.5 KiB')
    expect(countryFlag('VN')).toBe('🇻🇳')
    expect(countryFlag(null)).toBe('')
  })
})
