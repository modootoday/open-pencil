import { describe, expect, test } from 'bun:test'

import {
  normalizedCoverageText,
  webFontSubsetsForText,
  WebFontResolver
} from '@open-pencil/core/text'

describe('web font coverage requests', () => {
  test('normalizes coverage without splitting supplementary code points', () => {
    expect(normalizedCoverageText('界A界𠀀A')).toBe(normalizedCoverageText('A界𠀀'))
    expect(Array.from(normalizedCoverageText('𠀀'))).toEqual(['𠀀'])
  })

  test('requests script-specific subsets instead of Latin only', () => {
    expect(webFontSubsetsForText('مرحبا')).toContain('arabic')
    expect(webFontSubsetsForText('한글')).toContain('korean')
    expect(webFontSubsetsForText('かな')).toContain('japanese')
    expect(webFontSubsetsForText('你好')).toEqual(
      expect.arrayContaining(['chinese-simplified', 'chinese-traditional', 'japanese'])
    )
  })

  test('does not recursively proxy Tauri internal IPC fetches', async () => {
    const resolver = new WebFontResolver()
    const actualFetch = globalThis.fetch
    const originalFetchCalls: string[] = []
    const remoteFetchCalls: string[] = []
    const localResponse = () => new Response(null, { status: 204 })

    globalThis.fetch = (async (input: RequestInfo | URL) => {
      const url = typeof input === 'string' || input instanceof URL ? input.toString() : input.url
      originalFetchCalls.push(url)
      return localResponse()
    }) as typeof fetch
    resolver.setRemoteFetch(async (url) => {
      remoteFetchCalls.push(url)
      return localResponse()
    })

    try {
      const withFetchProxy = Reflect.get(resolver, 'withFetchProxy') as <T>(
        operation: () => Promise<T>
      ) => Promise<T>
      await Reflect.apply(withFetchProxy, resolver, [
        async () => {
          await fetch('http://ipc.localhost/proxy_http_request', {
            method: 'POST',
            body: '{"request":{}}'
          })
          await fetch('https://fonts.gstatic.com/font.woff2')
        }
      ])
    } finally {
      globalThis.fetch = actualFetch
    }

    expect(originalFetchCalls).toEqual(['http://ipc.localhost/proxy_http_request'])
    expect(remoteFetchCalls).toEqual(['https://fonts.gstatic.com/font.woff2'])
  })
})
