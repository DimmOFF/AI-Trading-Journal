import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import clsx from 'clsx'
import { BarChart3, BookOpen, CalendarDays, ChevronDown, ChevronRight, LayoutDashboard, List, MoreHorizontal, RefreshCw, Settings, Sparkles } from 'lucide-react'
import { useState, type ReactNode } from 'react'
import { isRouteErrorResponse, Link, NavLink, Outlet, useRouteError } from 'react-router-dom'
import { AccountSettingsModal } from './AccountSettings'
import { Badge } from './ui'
import { api } from '../lib/api'
import { groupKey, KIND_LABELS, useAccount } from '../lib/account'
import { ago, currency, pnlClass } from '../lib/format'
import type { AccountRow } from '../lib/types'

const NAV = [
  { to: '/', label: 'Dashboard', icon: LayoutDashboard, end: true },
  { to: '/calendar', label: 'Calendar', icon: CalendarDays },
  { to: '/trades', label: 'Trades', icon: List },
  { to: '/instruments', label: 'Instruments', icon: BarChart3 },
  { to: '/playbook', label: 'Playbook', icon: BookOpen },
  { to: '/coach', label: 'AI Coach', icon: Sparkles },
  { to: '/settings', label: 'Settings', icon: Settings },
]

function Brand() {
  const { data } = useQuery({ queryKey: ['status'], queryFn: api.status })
  return (
    <Link to="/" className="flex items-center gap-2.5 px-4 py-5 md:px-5">
      <span className="grid size-8 place-items-center rounded-xl bg-gradient-to-br from-accent to-accent-strong shadow-lg shadow-accent/25">
        <svg viewBox="0 0 32 32" className="size-5" aria-hidden>
          <path d="M6 22l6-7 5 4 9-11" fill="none" stroke="white" strokeWidth="3" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </span>
      <span className="leading-tight">
        <span className="block text-[15px] font-semibold tracking-tight">Trading Journal</span>
        <span className="block text-[11px] text-muted">MT5 · AI coach</span>
      </span>
      {data?.version && <span className="num ml-auto self-start text-[10px] text-muted/70">v{data.version}</span>}
    </Link>
  )
}

function AccountStatus() {
  const qc = useQueryClient()
  const { data } = useQuery({ queryKey: ['status'], queryFn: api.status, refetchInterval: 15_000 })
  const { current, data: overview } = useAccount()
  const sync = useMutation({ mutationFn: () => api.sync(), onSuccess: () => qc.invalidateQueries() })
  const mt5 = data?.accounts.filter((a) => a.source === 'mt5') ?? []
  const seen = mt5.map((a) => a.ea_seen_at).filter(Boolean).sort().at(-1) ?? null
  const live = seen !== null && Date.now() - new Date(seen).getTime() < 3 * 60_000
  const label = !data ? 'Checking…' : !data.mt5_folder_exists ? 'MT5 not connected' : live ? 'MT5 live' : mt5.length ? 'EA idle' : 'Waiting for EA'
  const money = current ?? overview?.total ?? null
  return (
    <div className="rounded-2xl border border-border bg-gradient-to-b from-surface-2/80 to-surface p-3.5 text-xs shadow-[inset_0_1px_0_0_rgb(255_255_255/0.04)]">
      {money && (
        <div className="mb-3">
          <div className="text-[11px] text-muted">Balance</div>
          <div className="num text-lg font-semibold tracking-tight">{currency(money.balance, money.currency)}</div>
        </div>
      )}
      <div className="flex items-center gap-2">
        <span className="relative flex size-2">
          {live && <span className="absolute inline-flex size-full animate-ping rounded-full bg-pos opacity-60" />}
          <span className={clsx('relative inline-flex size-2 rounded-full', live ? 'bg-pos' : data?.mt5_folder_exists ? 'bg-warn' : 'bg-muted')} />
        </span>
        <span className="font-medium text-ink">{label}</span>
        {data?.demo && <span className="ml-auto rounded bg-accent/15 px-1.5 py-0.5 text-[10px] font-semibold text-accent">DEMO</span>}
      </div>
      <div className="mt-1 text-muted">EA seen {ago(seen)}</div>
      <button
        onClick={() => sync.mutate()}
        disabled={sync.isPending}
        className="mt-2.5 inline-flex items-center gap-1.5 font-medium text-accent hover:underline disabled:opacity-50"
      >
        <RefreshCw size={12} className={clsx(sync.isPending && 'animate-spin')} /> Sync now
      </button>
    </div>
  )
}

function AccountsPanel() {
  const { accounts, groups, selected, setSelected, data } = useAccount()
  const [editing, setEditing] = useState<Parameters<typeof AccountSettingsModal>[0]['account']>(null)
  const [archiveOpen, setArchiveOpen] = useState(false)
  const total = data?.total
  const active = accounts.filter((a) => !a.archived)
  const archived = accounts.filter((a) => a.archived)
  const archiveGroup = groups.find((g) => g.key === 'archive')
  const archiveShown = archiveOpen || archived.some((a) => a.id === selected)

  const row = (a: AccountRow) => (
    <div key={a.id} className={clsx('group flex items-start gap-1 rounded-xl px-1.5 py-1.5', selected === a.id ? 'bg-surface-3/80' : 'hover:bg-surface-2/70')}>
      <button onClick={() => setSelected(a.id)} className="min-w-0 flex-1 text-left">
        <div className="flex items-center gap-1.5">
          <span className="truncate text-xs font-medium text-ink">{a.name}</span>
          {a.prop?.target_hit && <Badge tone="pos">Target</Badge>}
          {a.prop?.dd_breached && <Badge tone="neg">DD</Badge>}
        </div>
        <div className="mt-0.5 flex items-center justify-between gap-2 text-[11px] text-muted">
          <span className="truncate">{a.challenge ?? (a.kind ? KIND_LABELS[a.kind] : 'Unclassified')}</span>
          <span className={clsx('num whitespace-nowrap', pnlClass(a.net_pnl))}>{currency(a.balance, a.currency)}</span>
        </div>
        {a.prop?.target_amount != null && (
          <div className="mt-1 h-1 overflow-hidden rounded-full bg-surface-3" aria-hidden>
            <div
              className={clsx('h-full rounded-full', a.prop.target_hit ? 'bg-pos' : 'bg-accent')}
              style={{ width: `${Math.max(0, Math.min(100, (a.prop.target_progress ?? 0) * 100))}%` }}
            />
          </div>
        )}
      </button>
      <button
        aria-label={`Edit ${a.name}`}
        onClick={() => setEditing(a)}
        className="rounded p-1 text-muted opacity-0 transition-opacity group-hover:opacity-100 hover:text-ink focus:opacity-100"
      >
        <MoreHorizontal size={14} />
      </button>
    </div>
  )

  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between px-1 text-[11px] font-semibold tracking-wider text-muted/80 uppercase">
        <span>Accounts</span>
        {total && <span className="num text-[11px] font-medium tracking-normal text-ink-2 normal-case">{currency(total.balance, total.currency)}</span>}
      </div>
      <button
        onClick={() => setSelected(null)}
        className={clsx(
          'flex w-full items-center gap-2 rounded-xl px-2.5 py-2 text-left text-sm transition-colors',
          selected === null ? 'bg-surface-3/80 text-ink shadow-[inset_0_1px_0_0_rgb(255_255_255/0.05)]' : 'text-ink-2 hover:bg-surface-2/70 hover:text-ink',
        )}
      >
        <span className="flex-1 font-medium">All accounts</span>
        <span className="num text-xs text-muted">{total ? currency(total.equity, total.currency) : '—'}</span>
      </button>

      {accounts.length === 0 && <p className="px-2 text-xs text-muted">Waiting for the EA…</p>}

      {groups
        .filter((g) => g.key !== 'archive')
        .map((g) => (
          <div key={g.key} className="pt-1">
            <div className="flex items-center justify-between px-2 pb-1 text-[10px] font-semibold tracking-wider text-muted/70 uppercase">
              <span>{g.label}</span>
              <span className="num tracking-normal text-muted normal-case">{currency(g.balance, g.currency ?? 'USD')}</span>
            </div>
            {active.filter((a) => groupKey(a.kind) === g.key).map(row)}
          </div>
        ))}

      {archived.length > 0 && (
        <div className="pt-1">
          <button
            onClick={() => setArchiveOpen(!archiveOpen)}
            aria-expanded={archiveShown}
            className="flex w-full items-center gap-1 rounded px-2 pb-1 text-[10px] font-semibold tracking-wider text-muted/70 uppercase hover:text-muted"
          >
            {archiveShown ? <ChevronDown size={11} /> : <ChevronRight size={11} />}
            <span>Archive</span>
            <span className="num ml-auto tracking-normal text-muted normal-case">
              {currency(archiveGroup?.balance ?? archived.reduce((sum, a) => sum + a.balance, 0), archiveGroup?.currency ?? 'USD')}
            </span>
          </button>
          {archiveShown && archived.map(row)}
        </div>
      )}

      <AccountSettingsModal account={editing} onClose={() => setEditing(null)} />
    </div>
  )
}

export function RouteError() {
  const error = useRouteError()
  const message = isRouteErrorResponse(error) ? `${error.status} ${error.statusText}` : error instanceof Error ? error.message : String(error)
  return (
    <div className="mx-auto max-w-lg p-10 text-center">
      <h1 className="text-lg font-semibold">Something went wrong on this page</h1>
      <p className="mt-2 text-sm text-muted">{message}</p>
      <Link to="/" className="mt-4 inline-block text-sm text-accent hover:underline">
        Back to the dashboard
      </Link>
    </div>
  )
}

export function Layout({ children }: { children?: ReactNode }) {
  return (
    <div className="flex h-screen flex-col overflow-hidden md:flex-row">
      <aside className="border-b border-border bg-page/60 backdrop-blur-xl md:flex md:h-full md:w-60 md:shrink-0 md:flex-col md:border-r md:border-b-0">
        <Brand />
        <nav className="flex gap-1 overflow-x-auto px-3 pb-3 md:flex-col md:pb-0">
          <div className="hidden px-3 pb-1.5 text-[11px] font-semibold tracking-wider text-muted/80 uppercase md:block">Menu</div>
          {NAV.map(({ to, label, icon: Icon, end }) => (
            <NavLink
              key={to}
              to={to}
              end={end}
              className={({ isActive }) =>
                clsx(
                  'group relative flex shrink-0 items-center gap-3 rounded-xl px-3 py-2 text-sm font-medium transition-colors',
                  isActive ? 'bg-surface-3/80 text-ink shadow-[inset_0_1px_0_0_rgb(255_255_255/0.05)]' : 'text-ink-2 hover:bg-surface-2/70 hover:text-ink',
                )
              }
            >
              {({ isActive }) => (
                <>
                  {isActive && <span className="absolute top-1/2 left-0 hidden h-5 w-1 -translate-y-1/2 rounded-r-full bg-accent md:block" aria-hidden />}
                  <Icon size={17} aria-hidden className={clsx(isActive ? 'text-accent' : 'text-muted group-hover:text-ink-2')} />
                  {label}
                </>
              )}
            </NavLink>
          ))}
        </nav>
        <div className="hidden min-h-0 flex-1 overflow-y-auto px-3 pb-3 md:mt-4 md:block">
          <AccountsPanel />
        </div>
        <div className="hidden px-3 pb-3 md:block">
          <AccountStatus />
        </div>
      </aside>
      <main className="min-w-0 flex-1 overflow-y-auto px-4 py-6 md:px-8 md:py-8">
        <div className="mx-auto max-w-7xl">
          {children ?? <Outlet />}
        </div>
      </main>
    </div>
  )
}
