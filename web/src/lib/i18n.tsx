import { useQuery, useQueryClient } from '@tanstack/react-query'
import { createContext, useContext, useEffect, useMemo, type ReactNode } from 'react'
import { api } from './api'
import { setLang, translate, type Lang } from './locale'

interface I18nCtx {
  lang: Lang
  /** The stored choice; an unset value means English. */
  preference: Lang | null
  t: (key: string, vars?: Record<string, string | number>) => string
  setLanguage: (lang: Lang | null) => void
}

const Ctx = createContext<I18nCtx | null>(null)

export function I18nProvider({ children }: { children: ReactNode }) {
  const qc = useQueryClient()
  const { data } = useQuery({ queryKey: ['prefs'], queryFn: api.prefs })
  const preference = data?.language ?? null
  const lang = preference ?? 'en'
  // format.ts reads the language at call time; every page also re-renders through `t`.
  setLang(lang)
  useEffect(() => {
    document.documentElement.lang = lang
  }, [lang])
  const value = useMemo<I18nCtx>(
    () => ({
      lang,
      preference,
      t: (key, vars) => translate(lang, key, vars),
      setLanguage: (next) => {
        api
          .patchPrefs({ language: next })
          .then((prefs) => qc.setQueryData(['prefs'], prefs))
          .catch(() => {})
      },
    }),
    [lang, preference, qc],
  )
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>
}

export function useT(): I18nCtx {
  const ctx = useContext(Ctx)
  if (!ctx) throw new Error('useT must be used inside I18nProvider')
  return ctx
}
