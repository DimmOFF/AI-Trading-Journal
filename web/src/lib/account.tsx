import { useQuery } from '@tanstack/react-query'
import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from 'react'
import { api } from './api'
import type { AccountGroup, AccountKind, AccountOverview, AccountRow } from './types'

export const KIND_LABELS: Record<AccountKind, string> = {
  challenge1: 'Challenge phase 1',
  challenge2: 'Challenge phase 2',
  proplive: 'Prop live',
  real: 'Real',
}

export function groupKey(kind: AccountKind | null): AccountGroup['key'] {
  if (kind === 'challenge1' || kind === 'challenge2') return 'prop_phase'
  if (kind === 'proplive') return 'prop_live'
  if (kind === 'real') return 'real'
  return 'unclassified'
}

const KEY = 'tj.account'

function load(): number | null {
  try {
    const raw = localStorage.getItem(KEY)
    if (!raw || raw === 'all') return null
    const id = Number(raw)
    return Number.isInteger(id) ? id : null
  } catch {
    return null
  }
}

interface AccountCtx {
  data: AccountOverview | undefined
  accounts: AccountRow[]
  groups: AccountGroup[]
  selected: number | null
  setSelected: (id: number | null) => void
  /** Query parameters for every account-aware endpoint. */
  params: Record<string, string>
  current: AccountRow | null
}

const Ctx = createContext<AccountCtx | null>(null)

export function AccountProvider({ children }: { children: ReactNode }) {
  const { data } = useQuery({ queryKey: ['accounts'], queryFn: api.accounts, refetchInterval: 30_000 })
  const [selected, setState] = useState<number | null>(load)
  const accounts = useMemo(() => data?.accounts ?? [], [data])

  useEffect(() => {
    if (selected !== null && data && !accounts.some((a) => a.id === selected)) setState(null)
  }, [accounts, data, selected])

  const value = useMemo<AccountCtx>(
    () => ({
      data,
      accounts,
      groups: data?.groups ?? [],
      selected,
      setSelected: (id) => {
        setState(id)
        try {
          localStorage.setItem(KEY, id === null ? 'all' : String(id))
        } catch {
          /* storage unavailable */
        }
      },
      params: (selected === null ? {} : { account_id: String(selected) }) as Record<string, string>,
      current: accounts.find((a) => a.id === selected) ?? null,
    }),
    [accounts, data, selected],
  )

  return <Ctx.Provider value={value}>{children}</Ctx.Provider>
}

export function useAccount(): AccountCtx {
  const ctx = useContext(Ctx)
  if (!ctx) throw new Error('useAccount must be used inside AccountProvider')
  return ctx
}
