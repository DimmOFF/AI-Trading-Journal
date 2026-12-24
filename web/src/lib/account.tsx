import { useQuery, useQueryClient } from '@tanstack/react-query'
import { createContext, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { api } from './api'
import type { AccountGroup, AccountKind, AccountOverview, AccountRow, Prefs } from './types'

export const KIND_LABELS: Record<AccountKind, string> = {
  challenge1: 'Challenge phase 1',
  challenge2: 'Challenge phase 2',
  proplive: 'Prop live',
  real: 'Real',
  demo: 'Demo',
}

export function groupKey(kind: AccountKind | null): AccountGroup['key'] {
  if (kind === 'challenge1' || kind === 'challenge2') return 'prop_phase'
  if (kind === 'proplive') return 'prop_live'
  if (kind === 'real') return 'real'
  if (kind === 'demo') return 'demo'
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
  /** A whole account type (a sidebar group) instead of one account. */
  group: AccountGroup['key'] | null
  setGroup: (key: AccountGroup['key']) => void
  /** Sidebar group keys the user collapsed. */
  collapsed: string[]
  toggleGroup: (key: string) => void
  /** Query parameters for every account-aware endpoint. */
  params: Record<string, string>
  current: AccountRow | null
}

const Ctx = createContext<AccountCtx | null>(null)

export function AccountProvider({ children }: { children: ReactNode }) {
  const qc = useQueryClient()
  const { data } = useQuery({ queryKey: ['accounts'], queryFn: api.accounts, refetchInterval: 30_000 })
  const prefs = useQuery({ queryKey: ['prefs'], queryFn: api.prefs })
  const [selected, setState] = useState<number | null>(load)
  const [group, setGroupState] = useState<AccountGroup['key'] | null>(null)
  const touched = useRef(false)
  const accounts = useMemo(() => data?.accounts ?? [], [data])
  const collapsed = prefs.data?.collapsed_groups ?? []
  const groupIds = useMemo(
    () =>
      group === null
        ? []
        : accounts
            .filter((a) => (group === 'archive' ? a.archived : !a.archived && groupKey(a.kind) === group))
            .map((a) => a.id),
    [accounts, group],
  )

  useEffect(() => {
    if (touched.current || !prefs.data || !data) return
    touched.current = true
    const stored = prefs.data.account_id
    if (stored !== null && accounts.some((a) => a.id === stored)) {
      setState(stored)
      return
    }
    if (prefs.data.account_group) {
      setGroupState(prefs.data.account_group as AccountGroup['key'])
      setState(null)
      return
    }
    // First run after the config file appeared: migrate the old localStorage
    // choice, or fall back to "All accounts" when it points at a deleted row.
    const local = load()
    if (local !== null && accounts.some((a) => a.id === local)) {
      setState(local)
      api
        .patchPrefs({ account_id: local })
        .then((next) => qc.setQueryData(['prefs'], next))
        .catch(() => {})
    } else {
      setState(null)
    }
  }, [prefs.data, data, accounts, qc])

  useEffect(() => {
    if (selected !== null && data && !accounts.some((a) => a.id === selected)) setState(null)
  }, [accounts, data, selected])

  // A group whose last account was archived or removed falls back to All accounts.
  useEffect(() => {
    if (group === null || !data || groupIds.length > 0) return
    setGroupState(null)
    api
      .patchPrefs({ account_group: null })
      .then((next) => qc.setQueryData(['prefs'], next))
      .catch(() => {})
  }, [group, data, groupIds.length, qc])

  const value = useMemo<AccountCtx>(
    () => ({
      data,
      accounts,
      groups: data?.groups ?? [],
      selected,
      setSelected: (id) => {
        touched.current = true
        setState(id)
        setGroupState(null)
        try {
          localStorage.setItem(KEY, id === null ? 'all' : String(id))
        } catch {
          /* storage unavailable */
        }
        api
          .patchPrefs({ account_id: id, account_group: null })
          .then((next) => qc.setQueryData(['prefs'], next))
          .catch(() => {})
      },
      group,
      setGroup: (key) => {
        touched.current = true
        setState(null)
        setGroupState(key)
        api
          .patchPrefs({ account_id: null, account_group: key })
          .then((next) => qc.setQueryData(['prefs'], next))
          .catch(() => {})
      },
      collapsed,
      toggleGroup: (key) => {
        const next = collapsed.includes(key) ? collapsed.filter((k) => k !== key) : [...collapsed, key]
        qc.setQueryData(['prefs'], (old: Prefs | undefined) => (old ? { ...old, collapsed_groups: next } : old))
        api
          .patchPrefs({ collapsed_groups: next })
          .then((fresh) => qc.setQueryData(['prefs'], fresh))
          .catch(() => {})
      },
      params: (selected !== null
        ? { account_id: String(selected) }
        : groupIds.length
          ? { account_ids: groupIds.join(',') }
          : {}) as Record<string, string>,
      current: accounts.find((a) => a.id === selected) ?? null,
    }),
    [accounts, data, selected, group, groupIds, collapsed, qc],
  )

  return <Ctx.Provider value={value}>{children}</Ctx.Provider>
}

export function useAccount(): AccountCtx {
  const ctx = useContext(Ctx)
  if (!ctx) throw new Error('useAccount must be used inside AccountProvider')
  return ctx
}
