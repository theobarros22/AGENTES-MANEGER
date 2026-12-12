import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { CheckCircle2, Clock, GitBranch, Minus, Play, Plus, RefreshCw, Trophy, Users, XCircle } from 'lucide-react';
import { showToast } from '../../components/common/ToastContainer';
import { ACTIVE, STAGE_STYLE, call, short, type NextAction, type Project, type Stage, type TaskView } from './shared';

type ComparisonStatus = 'queued' | 'running' | 'awaiting_choice' | 'no_eligible' | 'winner_chosen' | 'winner_changed' | 'integrated';

interface Winner {
  taskId: string;
  candidateLabel: string;
  sha: string;
  actor: string;
  note: string;
  at: number;
}

interface ComparisonSummary {
  id: string;
  projectId: string;
  title: string;
  brief: string;
  status: ComparisonStatus;
  winner: Winner | null;
  createdAt: number;
  candidates: { taskId: string; label: string; stage: Stage; stageLabel: string; eligible: boolean }[];
}

interface Metrics {
  attempts: number;
  deliveries: number;
  filesChanged: number;
  insertions: number;
  deletions: number;
  checkStatus: string | null;
  checkDurationMs: number | null;
}

type Candidate = TaskView & { metrics: Metrics; eligible: boolean };

interface ComparisonDetail extends Omit<ComparisonSummary, 'candidates'> {
  candidates: Candidate[];
  sharedFiles: { file: string; candidates: string[] }[];
}

const STATUS_STYLE: Record<ComparisonStatus, string> = {
  queued: 'bg-gray-100 text-gray-700 dark:bg-base-300 dark:text-gray-300',
  running: 'bg-blue-100 text-blue-700 dark:bg-blue-900/40 dark:text-blue-300',
  awaiting_choice: 'bg-amber-100 text-amber-800 dark:bg-amber-900/40 dark:text-amber-300',
  no_eligible: 'bg-orange-100 text-orange-800 dark:bg-orange-900/40 dark:text-orange-300',
  winner_chosen: 'bg-emerald-100 text-emerald-700 dark:bg-emerald-900/40 dark:text-emerald-300',
  winner_changed: 'bg-orange-100 text-orange-800 dark:bg-orange-900/40 dark:text-orange-300',
  integrated: 'bg-green-600 text-white',
};

const LETTERS = ['A', 'B', 'C', 'D'];
const blankCandidate = (i: number) => ({ label: `Agente ${LETTERS[i]}`, executorCommand: '' });
const input = 'input input-bordered input-sm border border-gray-200 dark:border-base-300 rounded-lg';
const card = 'bg-white dark:bg-base-100 rounded-xl p-4 shadow-sm border border-gray-100 dark:border-base-200';
const primaryBtn = 'btn btn-sm rounded-full bg-blue-500 hover:bg-blue-600 text-white border-none';
const secondaryBtn = 'btn btn-sm rounded-full bg-white dark:bg-base-200 border border-gray-300 dark:border-base-300 hover:bg-gray-50';

function DiffBlock({ diff }: { diff: string }) {
  return (
    <pre className="mt-2 text-[11px] bg-black/5 dark:bg-black/30 p-2 rounded max-h-72 overflow-auto">
      {diff.split('\n').map((line, i) => (
        <div key={i} className={line.startsWith('+') && !line.startsWith('+++') ? 'text-emerald-700 dark:text-emerald-400' : line.startsWith('-') && !line.startsWith('---') ? 'text-red-700 dark:text-red-400' : ''}>{line || ' '}</div>
      ))}
    </pre>
  );
}

function CompareAgents({ projects, actor }: { projects: Project[]; actor: string }) {
  const { t } = useTranslation();
  const [list, setList] = useState<ComparisonSummary[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<ComparisonDetail | null>(null);
  const [busy, setBusy] = useState(false);
  const [form, setForm] = useState({ projectId: '', title: '', brief: '', start: true });
  const [candidates, setCandidates] = useState([blankCandidate(0), blankCandidate(1)]);

  const refresh = useCallback(async () => {
    try {
      const all = await call<{ comparisons: ComparisonSummary[] }>({ action: 'list' });
      setList([...(all.comparisons || [])].reverse());
      if (selectedId) setDetail(await call<ComparisonDetail>({ action: 'get_comparison', comparisonId: selectedId }));
    } catch (e) {
      showToast(String(e), 'error');
    }
  }, [selectedId]);

  useEffect(() => { refresh(); }, [refresh]);
  useEffect(() => {
    if (!form.projectId && projects[0]) setForm(f => ({ ...f, projectId: projects[0].id }));
  }, [projects, form.projectId]);

  const anyActive = (detail?.candidates || []).some(c => ACTIVE.includes(c.stage))
    || list.some(c => c.candidates.some(x => ACTIVE.includes(x.stage)));
  useEffect(() => {
    if (!anyActive) return;
    const timer = setInterval(refresh, 1500);
    return () => clearInterval(timer);
  }, [anyActive, refresh]);

  const run = async (payload: Record<string, unknown>, ok?: string) => {
    setBusy(true);
    try {
      const result = await call<{ duplicate?: boolean; id?: string }>({ actor, ...payload });
      if (result?.duplicate) showToast(t('orchestration.duplicate'), 'info');
      else if (ok) showToast(ok, 'success');
      return result;
    } catch (e) {
      showToast(String(e), 'error');
      return null;
    } finally {
      setBusy(false);
      await refresh();
    }
  };

  const create = async () => {
    const result = await run({ action: 'create_comparison', ...form, candidates }, t('orchestration.compare.created'));
    if (result?.id) {
      setSelectedId(result.id);
      setForm(f => ({ ...f, title: '', brief: '' }));
    }
  };

  const doAction = (task: TaskView, a: NextAction) => {
    const base = { taskId: task.id };
    switch (a.action) {
      case 'pick_winner':
        return run({ ...base, action: 'pick_winner', comparisonId: a.comparisonId, sha: a.sha }, t('orchestration.compare.winner_saved'));
      case 'decide':
        return run({ ...base, action: 'decide', choice: a.choice, sha: a.sha });
      case 'integrate':
        return run({ ...base, action: 'integrate', sha: a.sha });
      case 'retry':
        return run({ ...base, action: 'retry', attempt: a.attempt });
      default:
        return run({ ...base, action: a.action });
    }
  };

  const projectName = (id: string) => projects.find(p => p.id === id)?.name || id;
  const winnerTask = detail?.candidates.find(c => c.id === detail.winner?.taskId);
  const cols = detail?.candidates.length || 2;

  return (
    <div className="grid grid-cols-1 xl:grid-cols-4 gap-4">
      <div className="space-y-4">
        {projects.length === 0 ? (
          <div className={`${card} text-sm text-gray-500`}>{t('orchestration.compare.need_project')}</div>
        ) : (
          <div className={`${card} space-y-2`}>
            <div className="font-semibold flex items-center gap-2"><Users className="w-4 h-4" />{t('orchestration.compare.new')}</div>
            <p className="text-[11px] text-gray-500">{t('orchestration.compare.hint')}</p>
            <select className="select select-bordered select-sm border border-gray-200 dark:border-base-300 rounded-lg w-full" value={form.projectId} onChange={e => setForm({ ...form, projectId: e.target.value })}>
              {projects.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
            </select>
            <input className={`${input} w-full`} placeholder={t('orchestration.task_title')} value={form.title} onChange={e => setForm({ ...form, title: e.target.value })} />
            <textarea className="textarea textarea-bordered textarea-sm border border-gray-200 dark:border-base-300 rounded-lg w-full" rows={3} placeholder={t('orchestration.compare.brief')} value={form.brief} onChange={e => setForm({ ...form, brief: e.target.value })} />
            <div className="text-xs text-gray-500 pt-1">{t('orchestration.compare.agents', { count: candidates.length })}</div>
            {candidates.map((c, i) => (
              <div key={i} className="rounded-lg border border-gray-100 dark:border-base-200 p-2 space-y-1">
                <div className="flex gap-1">
                  <input className={`${input} flex-1`} value={c.label} onChange={e => setCandidates(cs => cs.map((x, j) => (j === i ? { ...x, label: e.target.value } : x)))} />
                  {candidates.length > 2 && (
                    <button className="btn btn-sm btn-ghost px-2" title={t('orchestration.compare.remove_agent')} onClick={() => setCandidates(cs => cs.filter((_, j) => j !== i))}>
                      <Minus className="w-4 h-4" />
                    </button>
                  )}
                </div>
                <textarea className="textarea textarea-bordered textarea-xs border border-gray-200 dark:border-base-300 rounded-lg w-full font-mono" rows={1} placeholder={t('orchestration.compare.agent_command')} value={c.executorCommand} onChange={e => setCandidates(cs => cs.map((x, j) => (j === i ? { ...x, executorCommand: e.target.value } : x)))} />
              </div>
            ))}
            {candidates.length < 4 && (
              <button className="btn btn-xs btn-ghost" onClick={() => setCandidates(cs => [...cs, blankCandidate(cs.length)])}>
                <Plus className="w-3 h-3" /> {t('orchestration.compare.add_agent')}
              </button>
            )}
            <p className="text-[11px] text-gray-500">{t('orchestration.compare.command_hint')}</p>
            <label className="flex items-center gap-2 text-sm cursor-pointer">
              <input type="checkbox" className="checkbox checkbox-sm" checked={form.start} onChange={e => setForm({ ...form, start: e.target.checked })} />
              {t('orchestration.compare.start_now')}
            </label>
            <button className={`${primaryBtn} w-full`} disabled={busy || !form.title || !form.projectId || candidates.some(c => !c.label.trim())} onClick={create}>
              <Play className="w-4 h-4" /> {t('orchestration.compare.create')}
            </button>
          </div>
        )}

        <div className="space-y-2">
          {list.length === 0 && <div className="text-sm text-gray-500 text-center py-6">{t('orchestration.compare.empty')}</div>}
          {list.map(c => (
            <button
              key={c.id}
              onClick={() => setSelectedId(c.id)}
              className={`w-full text-left ${card} !p-3 transition-colors ${selectedId === c.id ? '!border-primary' : 'hover:border-gray-300'}`}
            >
              <div className="flex items-center justify-between gap-2">
                <span className="font-medium truncate">{c.title}</span>
                <span className={`px-2 py-0.5 rounded-full text-[11px] whitespace-nowrap ${STATUS_STYLE[c.status]}`}>{t(`orchestration.compare.status_${c.status}`)}</span>
              </div>
              <div className="text-xs text-gray-500 mt-1">{projectName(c.projectId)}</div>
              <div className="flex flex-wrap gap-1 mt-2">
                {c.candidates.map(x => (
                  <span key={x.taskId} className={`px-1.5 py-0.5 rounded text-[10px] ${STAGE_STYLE[x.stage]}`} title={x.stageLabel}>
                    {c.winner?.taskId === x.taskId && '🏆 '}{x.label}
                  </span>
                ))}
              </div>
            </button>
          ))}
        </div>
      </div>

      <div className="xl:col-span-3 space-y-4">
        {!detail ? (
          <div className={`${card} p-10 text-center text-gray-500 text-sm`}>{t('orchestration.compare.select')}</div>
        ) : (
          <>
            <div className={card}>
              <div className="flex items-start justify-between gap-3 flex-wrap">
                <div className="min-w-0">
                  <div className="text-lg font-semibold">{detail.title}</div>
                  <div className="text-xs text-gray-500">{projectName(detail.projectId)} · {detail.id}</div>
                  {detail.brief && <p className="text-sm mt-2 whitespace-pre-wrap">{detail.brief}</p>}
                </div>
                <div className="flex items-center gap-2">
                  <span className={`px-3 py-1 rounded-full text-sm ${STATUS_STYLE[detail.status]}`}>{t(`orchestration.compare.status_${detail.status}`)}</span>
                  {detail.status === 'queued' && (
                    <button className={primaryBtn} disabled={busy} onClick={() => run({ action: 'start_comparison', comparisonId: detail.id })}>
                      <Play className="w-4 h-4" /> {t('orchestration.compare.start_all')}
                    </button>
                  )}
                  <button className="btn btn-sm btn-ghost" onClick={refresh} title={t('orchestration.refresh')}><RefreshCw className="w-4 h-4" /></button>
                </div>
              </div>
              {detail.winner && (
                <div className="mt-3 rounded-lg border border-emerald-300 bg-emerald-50 dark:bg-emerald-900/20 p-3 text-sm flex items-center justify-between gap-3 flex-wrap">
                  <div className="flex items-center gap-2">
                    <Trophy className="w-4 h-4 text-emerald-600" />
                    <span>
                      {t('orchestration.compare.winner_line', { label: detail.winner.candidateLabel, sha: short(detail.winner.sha), actor: detail.winner.actor })}
                    </span>
                  </div>
                  {winnerTask?.nextActions.filter(a => a.action === 'integrate').map(a => (
                    <button key="integrate" className={primaryBtn} disabled={busy} onClick={() => doAction(winnerTask, a)}>
                      {a.label} {short(a.sha)}
                    </button>
                  ))}
                  {detail.status === 'winner_changed' && <div className="w-full text-xs text-orange-700 dark:text-orange-300">{t('orchestration.compare.winner_changed_hint')}</div>}
                </div>
              )}
              {detail.sharedFiles.length > 0 && (
                <div className="mt-3 text-xs text-gray-500">
                  {t('orchestration.compare.shared_files')}{' '}
                  {detail.sharedFiles.map(f => <span key={f.file} className="font-mono mr-2" title={f.candidates.join(', ')}>{f.file} ({f.candidates.length})</span>)}
                </div>
              )}
            </div>

            {/* Side-by-side metrics */}
            <div className={`${card} overflow-x-auto`}>
              <table className="w-full text-sm">
                <thead>
                  <tr className="text-xs text-gray-500 text-left">
                    <th className="py-1 pr-3 font-normal">{t('orchestration.compare.agent')}</th>
                    <th className="py-1 pr-3 font-normal">{t('orchestration.compare.stage')}</th>
                    <th className="py-1 pr-3 font-normal">{t('orchestration.check')}</th>
                    <th className="py-1 pr-3 font-normal">{t('orchestration.tested_sha')}</th>
                    <th className="py-1 pr-3 font-normal text-right">{t('orchestration.compare.files')}</th>
                    <th className="py-1 pr-3 font-normal text-right">+/−</th>
                    <th className="py-1 pr-3 font-normal text-right">{t('orchestration.compare.attempts')}</th>
                    <th className="py-1 font-normal text-right">{t('orchestration.duration')}</th>
                  </tr>
                </thead>
                <tbody>
                  {detail.candidates.map(c => {
                    const check = c.currentDelivery?.check;
                    return (
                      <tr key={c.id} className="border-t border-gray-100 dark:border-base-200">
                        <td className="py-1.5 pr-3 font-medium whitespace-nowrap">{detail.winner?.taskId === c.id && <Trophy className="w-3 h-3 inline mr-1 text-emerald-600" />}{c.candidateLabel}</td>
                        <td className="py-1.5 pr-3"><span className={`px-2 py-0.5 rounded-full text-[11px] whitespace-nowrap ${STAGE_STYLE[c.stage]}`}>{c.stageLabel}</span></td>
                        <td className="py-1.5 pr-3 whitespace-nowrap">{check ? t(`orchestration.check_${check.status}`) : '—'}{check?.exitCode != null && check.status !== 'passed' ? ` (${check.exitCode})` : ''}</td>
                        <td className="py-1.5 pr-3 font-mono text-xs">{short(check?.testedSha)}</td>
                        <td className="py-1.5 pr-3 text-right tabular-nums">{c.metrics.filesChanged || '—'}</td>
                        <td className="py-1.5 pr-3 text-right tabular-nums whitespace-nowrap"><span className="text-emerald-600">+{c.metrics.insertions}</span> <span className="text-red-600">−{c.metrics.deletions}</span></td>
                        <td className="py-1.5 pr-3 text-right tabular-nums">{c.metrics.attempts || '—'}</td>
                        <td className="py-1.5 text-right tabular-nums whitespace-nowrap">{c.metrics.checkDurationMs != null ? `${c.metrics.checkDurationMs} ms` : '—'}</td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>

            <div className={`grid grid-cols-1 lg:grid-cols-2 gap-4 ${cols === 3 ? '2xl:grid-cols-3' : cols === 4 ? '2xl:grid-cols-4' : ''}`}>
              {detail.candidates.map(c => {
                const d = c.currentDelivery;
                const check = d?.check;
                const isWinner = detail.winner?.taskId === c.id;
                return (
                  <div key={c.id} className={`${card} space-y-3 min-w-0 ${isWinner ? '!border-emerald-400' : ''} ${c.stage === 'discarded' ? 'opacity-60' : ''}`}>
                    <div className="flex items-center justify-between gap-2">
                      <div className="font-semibold truncate">{isWinner && <Trophy className="w-4 h-4 inline mr-1 text-emerald-600" />}{c.candidateLabel}</div>
                      <span className={`px-2 py-0.5 rounded-full text-[11px] whitespace-nowrap ${STAGE_STYLE[c.stage]}`}>{c.stageLabel}</span>
                    </div>
                    <div className="text-xs text-gray-500 flex items-start gap-1"><Clock className="w-3 h-3 mt-0.5 shrink-0" />{c.waitingReason || c.lastReason}</div>
                    {c.worktree && (
                      <div className="text-xs font-mono text-gray-500 space-y-0.5">
                        <div className="flex items-center gap-1"><GitBranch className="w-3 h-3" />{c.worktree.branch}</div>
                        <div>{t('orchestration.branch_head')}: {short(c.branchHead)}{c.worktreeDirty && <span className="ml-1 text-orange-600">({t('orchestration.dirty')})</span>}</div>
                        <div className="truncate" title={c.executor}>{c.executor === 'external' ? t('orchestration.external_executor') : c.executor.replace(/^test:/, '')}</div>
                      </div>
                    )}
                    {d && (
                      <div className="text-sm space-y-1">
                        <div><span className="text-xs text-gray-500">{t('orchestration.delivered_sha')}:</span> <span className="font-mono">{short(d.headSha)}</span></div>
                        <div><span className="text-xs text-gray-500">{t('orchestration.summary')}:</span> {d.summary}</div>
                        <div><span className="text-xs text-gray-500">{t('orchestration.claimed')}:</span> {d.claimedStatus || '—'}</div>
                      </div>
                    )}
                    {check && (
                      <div className={`rounded-lg p-2 text-xs border ${check.status === 'passed' ? 'border-emerald-300 bg-emerald-50 dark:bg-emerald-900/20' : check.status === 'running' ? 'border-indigo-300 bg-indigo-50 dark:bg-indigo-900/20' : 'border-red-300 bg-red-50 dark:bg-red-900/20'}`}>
                        <div className="flex items-center gap-1 font-medium">
                          {check.status === 'passed' ? <CheckCircle2 className="w-3.5 h-3.5 text-emerald-600" /> : check.status === 'running' ? <Clock className="w-3.5 h-3.5" /> : <XCircle className="w-3.5 h-3.5 text-red-600" />}
                          {t(`orchestration.check_${check.status}`)} · {short(check.testedSha)}
                        </div>
                        <div className="mt-1 text-gray-500">{check.integrity}</div>
                        {c.checkLogTail && (
                          <details className="mt-1">
                            <summary className="cursor-pointer">{t('orchestration.compare.log')}</summary>
                            <pre className="mt-1 text-[11px] bg-black/5 dark:bg-black/30 p-2 rounded max-h-32 overflow-auto whitespace-pre-wrap">{c.checkLogTail}</pre>
                          </details>
                        )}
                      </div>
                    )}
                    {d && d.pending.length > 0 && (
                      <ul className="text-xs list-disc pl-5 text-orange-700 dark:text-orange-300">
                        {d.pending.map((p, i) => <li key={i}>{p}</li>)}
                      </ul>
                    )}
                    {c.diff && (
                      <details>
                        <summary className="cursor-pointer text-sm">{t('orchestration.diff')} <span className="text-xs text-gray-500 font-mono">{d?.diffStat.split('\n').pop()}</span></summary>
                        <DiffBlock diff={c.diff} />
                      </details>
                    )}
                    <div className="flex flex-wrap gap-2" title={c.eligible ? t('orchestration.compare.pick_hint', { sha: short(c.currentDelivery?.headSha) }) : undefined}>
                      {c.nextActions.filter(a => a.action !== 'integrate').map(a => (
                        <button
                          key={`${a.action}-${a.choice || ''}`}
                          disabled={busy}
                          onClick={() => doAction(c, a)}
                          className={a.action === 'pick_winner' ? primaryBtn : a.choice === 'request_changes' ? 'btn btn-sm rounded-full bg-amber-500 hover:bg-amber-600 text-white border-none' : secondaryBtn}
                        >
                          {a.action === 'pick_winner' && <Trophy className="w-4 h-4" />}
                          {a.action === 'pick_winner' ? t('orchestration.compare.pick') : `${a.label}${a.sha ? ` ${short(a.sha)}` : ''}`}
                        </button>
                      ))}
                    </div>
                  </div>
                );
              })}
            </div>
          </>
        )}
      </div>
    </div>
  );
}

export default CompareAgents;
