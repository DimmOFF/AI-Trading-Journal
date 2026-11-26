import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Trash2 } from 'lucide-react'
import { useEffect, useState } from 'react'
import { api } from '../lib/api'
import { KIND_LABELS } from '../lib/account'
import type { AccountKind, AccountRow } from '../lib/types'
import { Button, ErrorBox, Field, inputCls, Modal } from './ui'

const KINDS = Object.entries(KIND_LABELS) as [AccountKind, string][]

function numOrNull(value: string): number | null {
  const s = value.trim()
  if (!s) return null
  const n = Number(s)
  return Number.isFinite(n) ? n : null
}

export function AccountSettingsModal({ account, onClose }: { account: AccountRow | null; onClose: () => void }) {
  const qc = useQueryClient()
  const [kind, setKind] = useState('')
  const [challenge, setChallenge] = useState('')
  const [initial, setInitial] = useState('')
  const [target, setTarget] = useState('')
  const [maxDd, setMaxDd] = useState('')
  const [dailyDd, setDailyDd] = useState('')
  const [consistency, setConsistency] = useState('')
  const [minDays, setMinDays] = useState('')
  const [split, setSplit] = useState('')
  const [cost, setCost] = useState('')
  const [mode, setMode] = useState<'static' | 'trailing'>('static')
  const [archived, setArchived] = useState(false)
  const [confirm, setConfirm] = useState('')

  useEffect(() => {
    if (!account) return
    setKind(account.kind ?? '')
    setChallenge(account.challenge ?? '')
    setInitial(account.initial_balance === null ? '' : String(account.initial_balance))
    setTarget(account.target_pct === null ? '' : String(account.target_pct))
    setMaxDd(account.max_dd_pct === null ? '' : String(account.max_dd_pct))
    setDailyDd(account.daily_dd_pct === null ? '' : String(account.daily_dd_pct))
    setConsistency(account.consistency_pct === null ? '' : String(account.consistency_pct))
    setMinDays(account.min_days === null ? '' : String(account.min_days))
    setSplit(account.profit_split_pct === null ? '' : String(account.profit_split_pct))
    setCost(account.challenge_cost === null ? '' : String(account.challenge_cost))
    setMode(account.dd_mode ?? 'static')
    setArchived(account.archived)
    setConfirm('')
  }, [account])

  const save = useMutation({
    mutationFn: () =>
      api.patchAccount(account!.id, {
        kind: kind || null,
        challenge: challenge.trim() || null,
        initial_balance: numOrNull(initial),
        target_pct: numOrNull(target),
        max_dd_pct: numOrNull(maxDd),
        daily_dd_pct: numOrNull(dailyDd),
        consistency_pct: numOrNull(consistency),
        min_days: numOrNull(minDays),
        profit_split_pct: numOrNull(split),
        challenge_cost: numOrNull(cost),
        dd_mode: mode,
        archived,
      }),
    onSuccess: () => {
      qc.invalidateQueries()
      onClose()
    },
  })

  const remove = useMutation({
    mutationFn: () => api.deleteAccount(account!.id),
    onSuccess: () => {
      qc.invalidateQueries()
      onClose()
    },
  })

  const expected = account?.login ?? account?.name ?? ''
  const canRemove = expected !== '' && confirm.trim() === expected
  const error = save.error ?? remove.error

  return (
    <Modal open={account !== null} onClose={onClose} title={account ? `Account settings · ${account.name}` : 'Account settings'}>
      {account && (
        <div className="space-y-4">
          <div className="grid gap-3 sm:grid-cols-2">
            <Field label="Account type">
              <select className={inputCls} value={kind} onChange={(e) => setKind(e.target.value)}>
                <option value="">Unclassified</option>
                {KINDS.map(([value, label]) => (
                  <option key={value} value={value}>
                    {label}
                  </option>
                ))}
              </select>
            </Field>
            <Field label="Challenge label" hint="Shared name that groups phases of the same challenge.">
              <input className={inputCls} value={challenge} maxLength={64} placeholder="e.g. FTMO 100k" onChange={(e) => setChallenge(e.target.value)} />
            </Field>
          </div>

          <div className="grid gap-3 sm:grid-cols-2">
            <Field label="Initial balance" hint="Rules are measured from this balance.">
              <input className={inputCls} inputMode="decimal" value={initial} onChange={(e) => setInitial(e.target.value)} />
            </Field>
            <Field label="Profit target %">
              <input className={inputCls} inputMode="decimal" value={target} onChange={(e) => setTarget(e.target.value)} />
            </Field>
            <Field label="Max drawdown %">
              <input className={inputCls} inputMode="decimal" value={maxDd} onChange={(e) => setMaxDd(e.target.value)} />
            </Field>
            <Field label="Daily drawdown %">
              <input className={inputCls} inputMode="decimal" value={dailyDd} onChange={(e) => setDailyDd(e.target.value)} />
            </Field>
            <Field label="Drawdown mode" hint="Static measures from the initial balance, trailing from the peak balance.">
              <select className={inputCls} value={mode} onChange={(e) => setMode(e.target.value as 'static' | 'trailing')}>
                <option value="static">Static</option>
                <option value="trailing">Trailing</option>
              </select>
            </Field>
            <Field label="Consistency %" hint="The best day's profit as a share of total profit; above this breaches the rule.">
              <input className={inputCls} inputMode="decimal" value={consistency} onChange={(e) => setConsistency(e.target.value)} />
            </Field>
            <Field label="Min trading days" hint="Days with at least one closed trade in the phase.">
              <input className={inputCls} inputMode="numeric" value={minDays} onChange={(e) => setMinDays(e.target.value)} />
            </Field>
            <Field label="Profit split %" hint="The share of the profit the trader keeps. Empty turns the payout off.">
              <input className={inputCls} inputMode="decimal" value={split} onChange={(e) => setSplit(e.target.value)} />
            </Field>
            <Field label="Attempt cost" hint="The fee paid for this attempt, in the account currency.">
              <input className={inputCls} inputMode="decimal" value={cost} onChange={(e) => setCost(e.target.value)} />
            </Field>
          </div>

          <label className="flex items-center gap-2 rounded-xl border border-border px-3 py-2 text-sm text-ink-2">
            <input type="checkbox" className="size-4 accent-accent" checked={archived} onChange={(e) => setArchived(e.target.checked)} />
            <span>
              Archive account <span className="text-muted">— keeps it out of the active groups</span>
            </span>
          </label>

          {error && <ErrorBox error={error} />}

          <div className="flex justify-end gap-2">
            <Button variant="ghost" onClick={onClose}>
              Cancel
            </Button>
            <Button variant="primary" disabled={save.isPending} onClick={() => save.mutate()}>
              {save.isPending ? 'Saving…' : 'Save'}
            </Button>
          </div>

          {account.source !== 'manual' && (
            <div className="mt-2 rounded-xl border border-neg/30 p-3">
              <div className="text-xs font-semibold text-neg">Remove account</div>
              <p className="mt-1 text-xs text-muted">
                Deletes every trade, deal and screenshot of this account. The EA cannot bring it back.
              </p>
              <div className="mt-2 flex flex-col gap-2 sm:flex-row sm:items-end">
                <Field label={`Type ${expected} to confirm`}>
                  <input className={inputCls} value={confirm} onChange={(e) => setConfirm(e.target.value)} />
                </Field>
                <Button variant="danger" disabled={!canRemove || remove.isPending} onClick={() => remove.mutate()}>
                  <Trash2 size={14} /> {remove.isPending ? 'Removing…' : 'Remove'}
                </Button>
              </div>
            </div>
          )}
        </div>
      )}
    </Modal>
  )
}
