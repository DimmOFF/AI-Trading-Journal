import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import clsx from 'clsx'
import { BookOpen, Pencil, Plus, Trash2 } from 'lucide-react'
import { useEffect, useState } from 'react'
import { Button, Card, Empty, ErrorBox, Field, PageHeader, Spinner, inputCls } from '../components/ui'
import { api } from '../lib/api'
import { useT } from '../lib/i18n'
import type { PlaybookEntry, Settings } from '../lib/types'

const toText = (items: string[]) => items.join('\n')
const toItems = (text: string) =>
  text
    .split('\n')
    .map((s) => s.trim())
    .filter(Boolean)

function EntryCard({
  entry,
  index,
  editing,
  checked,
  onChange,
  onRemove,
  onCheck,
}: {
  entry: PlaybookEntry
  index: number
  editing: boolean
  checked: Record<string, boolean>
  onChange: (entry: PlaybookEntry) => void
  onRemove: () => void
  onCheck: (key: string, value: boolean) => void
}) {
  const { t: tr } = useT()
  const items = entry.checklist.filter((item) => item.trim())
  return (
    <Card
      title={entry.setup.trim() || tr('Untitled setup')}
      icon={BookOpen}
      action={
        editing ? (
          <Button size="sm" variant="danger" onClick={onRemove} aria-label={tr('Remove {name}', { name: entry.setup || tr('setup') })}>
            <Trash2 size={13} /> {tr('Remove')}
          </Button>
        ) : undefined
      }
    >
      {editing ? (
        <div className="space-y-3">
          <Field label={tr('Setup')}>
            <input
              className={inputCls}
              value={entry.setup}
              onChange={(e) => onChange({ ...entry, setup: e.target.value })}
              placeholder={tr('Breakout')}
            />
          </Field>
          <Field label={tr('Entry rules')}>
            <textarea
              className={inputCls}
              rows={3}
              value={entry.rules}
              onChange={(e) => onChange({ ...entry, rules: e.target.value })}
              placeholder={tr('When to take it, and when to skip it.')}
            />
          </Field>
          <Field label={tr('Checklist')} hint={tr('One item per line.')}>
            <textarea
              className={inputCls}
              rows={4}
              value={toText(entry.checklist)}
              onChange={(e) => onChange({ ...entry, checklist: e.target.value.split('\n') })}
              placeholder={tr('Higher-timeframe bias agrees\nRisk at or below 1%\nNo news in the next 30 minutes')}
            />
          </Field>
        </div>
      ) : (
        <>
          <p className={clsx('whitespace-pre-line text-sm', entry.rules.trim() ? 'text-ink-2' : 'text-muted')}>
            {entry.rules.trim() || tr('No entry rules yet.')}
          </p>
          {items.length > 0 && (
            <ul className="mt-4 space-y-2">
              {items.map((item, i) => {
                const key = `${index}:${i}`
                return (
                  <li key={key}>
                    <label className="flex cursor-pointer items-start gap-2 text-sm">
                      <input
                        type="checkbox"
                        className="mt-0.5 size-4 accent-accent"
                        checked={!!checked[key]}
                        onChange={(e) => onCheck(key, e.target.checked)}
                      />
                      <span className={clsx(checked[key] && 'text-muted line-through')}>{item}</span>
                    </label>
                  </li>
                )
              })}
            </ul>
          )}
        </>
      )}
    </Card>
  )
}

export function PlaybookPage() {
  const { t: tr } = useT()
  const qc = useQueryClient()
  const { data, isLoading, error } = useQuery({ queryKey: ['settings'], queryFn: api.settings })
  const [draft, setDraft] = useState<PlaybookEntry[] | null>(null)
  const [editing, setEditing] = useState(false)
  const [checked, setChecked] = useState<Record<string, boolean>>({})

  useEffect(() => {
    if (data && !editing) setDraft(data.playbook ?? [])
  }, [data, editing])

  const save = useMutation({
    mutationFn: (entries: PlaybookEntry[]) =>
      api.patchSettings({
        playbook: entries.map((entry) => ({ ...entry, setup: entry.setup.trim(), checklist: toItems(toText(entry.checklist)) })),
      }),
    onSuccess: (next: Settings) => {
      qc.setQueryData(['settings'], next)
      setEditing(false)
      setChecked({})
    },
  })

  const entries = draft ?? data?.playbook ?? []
  const change = (index: number, entry: PlaybookEntry) => setDraft(entries.map((e, i) => (i === index ? entry : e)))
  const remove = (index: number) => setDraft(entries.filter((_, i) => i !== index))
  const startEdit = () => {
    setDraft((data?.playbook ?? []).map((entry) => ({ ...entry, checklist: [...entry.checklist] })))
    setEditing(true)
  }
  const cancel = () => {
    setDraft(data?.playbook ?? [])
    setEditing(false)
  }

  return (
    <>
      <PageHeader title={tr('Playbook')} sub={tr('Your setups, their entry rules and the checklist to run before a trade.')}>
        {editing ? (
          <>
            <Button variant="ghost" onClick={cancel}>
              {tr('Cancel')}
            </Button>
            <Button variant="primary" onClick={() => save.mutate(entries)} disabled={save.isPending}>
              {tr('Save')}
            </Button>
          </>
        ) : (
          <Button onClick={startEdit}>
            <Pencil size={14} /> {tr('Edit')}
          </Button>
        )}
      </PageHeader>
      {isLoading && <Spinner />}
      {error && <ErrorBox error={error} />}
      {save.error && <ErrorBox error={save.error} />}
      {data && entries.length === 0 && (
        <Empty title={tr('No setups in the playbook yet')} icon={BookOpen}>
          {tr('Add the setups you actually trade, with their entry rules and a checklist to run before entering.')}
        </Empty>
      )}
      {entries.length > 0 && (
        <div className="grid gap-4 lg:grid-cols-2">
          {entries.map((entry, index) => (
            <EntryCard
              key={index}
              entry={entry}
              index={index}
              editing={editing}
              checked={checked}
              onChange={(next) => change(index, next)}
              onRemove={() => remove(index)}
              onCheck={(key, value) => setChecked((c) => ({ ...c, [key]: value }))}
            />
          ))}
        </div>
      )}
      {editing && (
        <div className="mt-4">
          <Button onClick={() => setDraft([...entries, { setup: '', rules: '', checklist: [] }])}>
            <Plus size={14} /> {tr('Add setup')}
          </Button>
        </div>
      )}
    </>
  )
}
