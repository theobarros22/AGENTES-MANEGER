import { Fragment, useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { CheckCircle2, ChevronRight, Clock, GitBranch, Minus, Play, Plus, RefreshCw, UsersRound, XCircle } from 'lucide-react';
import { showToast } from '../../components/common/ToastContainer';
import { ACTIVE, STAGE_STYLE, call, short, type NextAction, type Project, type Question, type Stage, type TaskView } from './shared';
import { QuestionCard } from './Questions';

type TeamStatus =
  | 'queued' | 'implementing' | 'verifying' | 'reviewing' | 'role_error' | 'waiting_user'
  | 'fixing' | 'awaiting_you' | 'approved' | 'integrated' | 'blocked' | 'uncertain' | 'discarded' | 'quota_paused';
type RoleKind = 'dev' | 'reviewer' | 'qa';
type RoleStatus = 'pending' | 'working' | 'delivered' | 'running' | 'approved' | 'requested_changes' | 'asked_user' | 'error' | 'blocked' | 'quota_paused';

interface PipelineRole { index: number; role: RoleKind; label: string; executor: string; status: RoleStatus }

interface RoleRun {
  id: string;
  roleIndex: number;
  label: string;
  sha: string;
  attempt: number;
  status: 'running' | 'approved' | 'requested_changes' | 'asked_user' | 'error' | 'superseded' | 'quota_paused';
  notes: string;
  startedAt: number;
  finishedAt: number | null;
  logTail?: string;
}

interface TeamSummary {
  id: string;
  projectId: string;
  title: string;
  brief: string;
  taskId: string;
  autoHandoff: boolean;
  status: TeamStatus;
  holder: string;
  stage: Stage;
  stageLabel: string;
  attempt: number;
  headSha: string | null;
  pipeline: PipelineRole[];
}

interface TeamDetail extends TeamSummary {
  task: TaskView;
  runs: RoleRun[];
}

const ROLE_STYLE: Record<RoleStatus, string> = {
  pending: 'border-gray-200 dark:border-base-300 text-gray-500',
  working: 'border-blue-300 bg-blue-50 dark:bg-blue-900/20',
  delivered: 'border-emerald-300 bg-emerald-50 dark:bg-emerald-900/20',
  running: 'border-indigo-300 bg-indigo-50 dark:bg-indigo-900/20',
  approved: 'border-emerald-300 bg-emerald-50 dark:bg-emerald-900/20',
  requested_changes: 'border-orange-300 bg-orange-50 dark:bg-orange-900/20',
  asked_user: 'border-amber-300 bg-amber-50 dark:bg-amber-900/20',
  quota_paused: 'border-amber-300 bg-amber-50 dark:bg-amber-900/20',
  error: 'border-red-300 bg-red-50 dark:bg-red-900/20',
  blocked: 'border-red-300 bg-red-50 dark:bg-red-900/20',
};

const input = 'input input-bordered input-sm border border-gray-200 dark:border-base-300 rounded-lg';
const card = 'bg-white dark:bg-base-100 rounded-xl p-4 shadow-sm border border-gray-100 dark:border-base-200';
const primaryBtn = 'btn btn-sm rounded-full bg-blue-500 hover:bg-blue-600 text-white border-none';
const secondaryBtn = 'btn btn-sm rounded-full bg-white dark:bg-base-200 border border-gray-300 dark:border-base-300 hover:bg-gray-50';

interface RoleForm { role: RoleKind; label: string; executorCommand: string }
const defaultRoles = (): RoleForm[] => [
  { role: 'dev', label: 'Implementador', executorCommand: '' },
  { role: 'reviewer', label: 'Revisor', executorCommand: '' },
  { role: 'qa', label: 'QA', executorCommand: '' },
];

function Teams({ projects, actor, onChanged }: { projects: Project[]; actor: string; onChanged: () => void }) {
  const { t } = useTranslation();
  const [list, setList] = useState<TeamSummary[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<TeamDetail | null>(null);
  const [busy, setBusy] = useState(false);
  const [form, setForm] = useState({ projectId: '', title: '', brief: '', start: true, autoHandoff: true });
  const [roles, setRoles] = useState<RoleForm[]>(defaultRoles);

  const refresh = useCallback(async () => {
    try {
      const all = await call<{ teams: TeamSummary[] }>({ action: 'list' });
      setList([...(all.teams || [])].reverse());
      if (selectedId) setDetail(await call<TeamDetail>({ action: 'get_team', teamId: selectedId }));
    } catch (e) {
      showToast(String(e), 'error');
    }
  }, [selectedId]);

  useEffect(() => { refresh(); }, [refresh]);
  useEffect(() => {
    if (!form.projectId && projects[0]) setForm(f => ({ ...f, projectId: projects[0].id }));
  }, [projects, form.projectId]);

  const anyActive = list.some(x => ACTIVE.includes(x.stage)) || (detail ? ACTIVE.includes(detail.stage) : false);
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
      onChanged();
    }
  };

  const create = async () => {
    const result = await run({ action: 'create_team', ...form, roles }, t('orchestration.teams.created'));
    if (result?.id) {
      setSelectedId(result.id);
      setForm(f => ({ ...f, title: '', brief: '' }));
    }
  };

  const answer = (q: Question, text: string) =>
    run({ action: 'answer_question', taskId: detail?.taskId, questionId: q.id, answer: text }, t('orchestration.questions.sent'));

  const doAction = (task: TaskView, a: NextAction) => {
    const base = { taskId: task.id };
    switch (a.action) {
      case 'decide':
        return run({ ...base, action: 'decide', choice: a.choice, sha: a.sha });
      case 'integrate':
        return run({ ...base, action: 'integrate', sha: a.sha });
      case 'retry':
        return run({ ...base, action: 'retry', attempt: a.attempt });
      case 'answer_question':
        return undefined; // answered on the card
      default:
        return run({ ...base, action: a.action });
    }
  };

  const projectName = (id: string) => projects.find(p => p.id === id)?.name || id;
  const setRole = (i: number, patch: Partial<RoleForm>) => setRoles(rs => rs.map((r, j) => (j === i ? { ...r, ...patch } : r)));
  const task = detail?.task;
  const delivery = task?.currentDelivery;
  const check = delivery?.check;
  const openQuestion = task?.questions?.slice().reverse().find(q => !q.answer);

  return (
    <div className="grid grid-cols-1 xl:grid-cols-4 gap-4">
      <div className="space-y-4">
        {projects.length === 0 ? (
          <div className={`${card} text-sm text-gray-500`}>{t('orchestration.teams.need_project')}</div>
        ) : (
          <div className={`${card} space-y-2`}>
            <div className="font-semibold flex items-center gap-2"><UsersRound className="w-4 h-4" />{t('orchestration.teams.new')}</div>
            <p className="text-[11px] text-gray-500">{t('orchestration.teams.hint')}</p>
            <select className="select select-bordered select-sm border border-gray-200 dark:border-base-300 rounded-lg w-full" value={form.projectId} onChange={e => setForm({ ...form, projectId: e.target.value })}>
              {projects.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
            </select>
            <input className={`${input} w-full`} placeholder={t('orchestration.task_title')} value={form.title} onChange={e => setForm({ ...form, title: e.target.value })} />
            <textarea className="textarea textarea-bordered textarea-sm border border-gray-200 dark:border-base-300 rounded-lg w-full" rows={3} placeholder={t('orchestration.teams.brief')} value={form.brief} onChange={e => setForm({ ...form, brief: e.target.value })} />
            <div className="text-xs text-gray-500 pt-1">{t('orchestration.teams.roles', { count: roles.length })}</div>
            {roles.map((r, i) => (
              <div key={i} className="rounded-lg border border-gray-100 dark:border-base-200 p-2 space-y-1">
                <div className="flex gap-1 items-center">
                  <span className="text-[11px] text-gray-500 w-4 tabular-nums">{i + 1}</span>
                  {i === 0 ? (
                    <span className="text-xs px-2 py-1 rounded bg-gray-100 dark:bg-base-200">{t('orchestration.teams.role_dev')}</span>
                  ) : (
                    <select className="select select-bordered select-xs border border-gray-200 dark:border-base-300 rounded" value={r.role} onChange={e => setRole(i, { role: e.target.value as RoleKind })}>
                      <option value="reviewer">{t('orchestration.teams.role_reviewer')}</option>
                      <option value="qa">{t('orchestration.teams.role_qa')}</option>
                    </select>
                  )}
                  <input className={`${input} input-xs flex-1 min-w-0`} value={r.label} onChange={e => setRole(i, { label: e.target.value })} />
                  {i > 0 && roles.length > 2 && (
                    <button className="btn btn-xs btn-ghost px-1" title={t('orchestration.teams.remove_role')} onClick={() => setRoles(rs => rs.filter((_, j) => j !== i))}>
                      <Minus className="w-3 h-3" />
                    </button>
                  )}
                </div>
                <textarea
                  className="textarea textarea-bordered textarea-xs border border-gray-200 dark:border-base-300 rounded-lg w-full font-mono"
                  rows={1}
                  placeholder={i === 0 ? t('orchestration.teams.dev_command') : t('orchestration.teams.role_command')}
                  value={r.executorCommand}
                  onChange={e => setRole(i, { executorCommand: e.target.value })}
                />
              </div>
            ))}
            {roles.length < 4 && (
              <button className="btn btn-xs btn-ghost" onClick={() => setRoles(rs => [...rs, { role: 'reviewer', label: `Revisor ${rs.length}`, executorCommand: '' }])}>
                <Plus className="w-3 h-3" /> {t('orchestration.teams.add_role')}
              </button>
            )}
            <p className="text-[11px] text-gray-500">{t('orchestration.teams.command_hint')}</p>
            <label className="flex items-center gap-2 text-sm cursor-pointer">
              <input type="checkbox" className="checkbox checkbox-sm" checked={form.autoHandoff} onChange={e => setForm({ ...form, autoHandoff: e.target.checked })} />
              {t('orchestration.teams.auto_handoff')}
            </label>
            <label className="flex items-center gap-2 text-sm cursor-pointer">
              <input type="checkbox" className="checkbox checkbox-sm" checked={form.start} onChange={e => setForm({ ...form, start: e.target.checked })} />
              {t('orchestration.teams.start_now')}
            </label>
            <button
              className={`${primaryBtn} w-full`}
              disabled={busy || !form.title || !form.projectId || roles.some(r => !r.label.trim()) || roles.slice(1).some(r => !r.executorCommand.trim())}
              onClick={create}
            >
              <Play className="w-4 h-4" /> {t('orchestration.teams.create')}
            </button>
          </div>
        )}

        <div className="space-y-2">
          {list.length === 0 && <div className="text-sm text-gray-500 text-center py-6">{t('orchestration.teams.empty')}</div>}
          {list.map(x => (
            <button
              key={x.id}
              onClick={() => setSelectedId(x.id)}
              className={`w-full text-left ${card} !p-3 transition-colors ${selectedId === x.id ? '!border-primary' : 'hover:border-gray-300'}`}
            >
              <div className="flex items-center justify-between gap-2">
                <span className="font-medium truncate">{x.title}</span>
                <span className={`px-2 py-0.5 rounded-full text-[11px] whitespace-nowrap ${STAGE_STYLE[x.stage]}`}>{t(`orchestration.teams.status_${x.status}`)}</span>
              </div>
              <div className="text-xs text-gray-500 mt-1">{projectName(x.projectId)}{x.holder ? ` · ${t('orchestration.teams.with', { who: x.holder })}` : ''}</div>
              <div className="flex flex-wrap gap-1 mt-2">
                {x.pipeline?.map(r => (
                  <span key={r.index} className={`px-1.5 py-0.5 rounded border text-[10px] ${ROLE_STYLE[r.status]}`}>{r.label}</span>
                ))}
              </div>
            </button>
          ))}
        </div>
      </div>

      <div className="xl:col-span-3 space-y-4">
        {!detail || !task ? (
          <div className={`${card} p-10 text-center text-gray-500 text-sm`}>{t('orchestration.teams.select')}</div>
        ) : (
          <>
            <div className={card}>
              <div className="flex items-start justify-between gap-3 flex-wrap">
                <div className="min-w-0">
                  <div className="text-lg font-semibold">{detail.title}</div>
                  <div className="text-xs text-gray-500">{projectName(detail.projectId)} · {detail.id} · {t('orchestration.attempt')} {detail.attempt}</div>
                  {detail.brief && <p className="text-sm mt-2 whitespace-pre-wrap">{detail.brief}</p>}
                </div>
                <div className="flex items-center gap-2">
                  <span className={`px-3 py-1 rounded-full text-sm ${STAGE_STYLE[detail.stage]}`}>{t(`orchestration.teams.status_${detail.status}`)}</span>
                  <button className="btn btn-sm btn-ghost" onClick={refresh} title={t('orchestration.refresh')}><RefreshCw className="w-4 h-4" /></button>
                </div>
              </div>

              {/* Hand-off chain: who has the work and what each role said about the current SHA */}
              <div className="mt-4 flex items-stretch gap-1 overflow-x-auto pb-1">
                {detail.pipeline.map((r, i) => (
                  <Fragment key={r.index}>
                    {i > 0 && <ChevronRight className="w-4 h-4 self-center text-gray-400 shrink-0" />}
                    <div className={`rounded-lg border px-3 py-2 min-w-[150px] ${ROLE_STYLE[r.status]}`}>
                      <div className="text-sm font-medium">{r.label}</div>
                      <div className="text-[11px] text-gray-500">{t(`orchestration.teams.role_${r.role}`)} · <span className="font-mono">{r.executor === 'external' ? t('orchestration.external_executor') : r.executor.replace(/^test:/, '').slice(0, 28)}</span></div>
                      <div className="text-xs mt-1">{t(`orchestration.teams.role_status_${r.status}`)}</div>
                    </div>
                  </Fragment>
                ))}
                <ChevronRight className="w-4 h-4 self-center text-gray-400 shrink-0" />
                <div className={`rounded-lg border px-3 py-2 min-w-[120px] ${['awaiting_you', 'approved', 'integrated'].includes(detail.status) ? ROLE_STYLE.approved : ROLE_STYLE.pending}`}>
                  <div className="text-sm font-medium">{t('orchestration.teams.you')}</div>
                  <div className="text-xs mt-1">{t('orchestration.teams.final_review')}</div>
                </div>
              </div>

              <div className="mt-3 text-xs text-gray-500 flex items-start gap-1"><Clock className="w-3 h-3 mt-0.5 shrink-0" />{task.waitingReason || task.lastReason}</div>
            </div>

            {openQuestion && <QuestionCard question={openQuestion} busy={busy} onAnswer={answer} />}

            <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
              <div className={`${card} space-y-3 min-w-0`}>
                <div className="font-semibold">{t('orchestration.delivery')}</div>
                {task.worktree && (
                  <div className="text-xs font-mono text-gray-500 space-y-0.5">
                    <div className="flex items-center gap-1"><GitBranch className="w-3 h-3" />{task.worktree.branch}</div>
                    <div>{t('orchestration.base_sha')}: {short(task.worktree.baseSha)} · {t('orchestration.branch_head')}: {short(task.branchHead)}{task.worktreeDirty && <span className="ml-1 text-orange-600">({t('orchestration.dirty')})</span>}</div>
                  </div>
                )}
                {delivery ? (
                  <div className="text-sm space-y-1">
                    <div><span className="text-xs text-gray-500">{t('orchestration.delivered_sha')}:</span> <span className="font-mono">{short(delivery.headSha)}</span></div>
                    <div><span className="text-xs text-gray-500">{t('orchestration.summary')}:</span> {delivery.summary}</div>
                  </div>
                ) : <div className="text-sm text-gray-500">{t('orchestration.teams.no_delivery')}</div>}
                {check && (
                  <div className={`rounded-lg p-2 text-xs border ${check.status === 'passed' ? 'border-emerald-300 bg-emerald-50 dark:bg-emerald-900/20' : check.status === 'running' ? 'border-indigo-300 bg-indigo-50 dark:bg-indigo-900/20' : 'border-red-300 bg-red-50 dark:bg-red-900/20'}`}>
                    <div className="flex items-center gap-1 font-medium">
                      {check.status === 'passed' ? <CheckCircle2 className="w-3.5 h-3.5 text-emerald-600" /> : check.status === 'running' ? <Clock className="w-3.5 h-3.5" /> : <XCircle className="w-3.5 h-3.5 text-red-600" />}
                      {t(`orchestration.check_${check.status}`)} · {short(check.testedSha)}
                    </div>
                    <div className="mt-1 text-gray-500">{check.integrity}</div>
                  </div>
                )}
                {task.diff && (
                  <details>
                    <summary className="cursor-pointer text-sm">{t('orchestration.diff')} <span className="text-xs text-gray-500 font-mono">{delivery?.diffStat.split('\n').pop()}</span></summary>
                    <pre className="mt-2 text-[11px] bg-black/5 dark:bg-black/30 p-2 rounded max-h-72 overflow-auto">{task.diff}</pre>
                  </details>
                )}
                <div className="flex flex-wrap gap-2">
                  {task.nextActions.filter(a => a.action !== 'answer_question').map(a => (
                    <button
                      key={`${a.action}-${a.choice || ''}`}
                      disabled={busy}
                      onClick={() => doAction(task, a)}
                      className={a.choice === 'approve' || a.action === 'integrate' || a.action === 'start' ? primaryBtn : a.choice === 'request_changes' ? 'btn btn-sm rounded-full bg-amber-500 hover:bg-amber-600 text-white border-none' : secondaryBtn}
                    >
                      {a.label}{a.sha ? ` ${short(a.sha)}` : ''}
                    </button>
                  ))}
                </div>
              </div>

              <div className={`${card} space-y-2 min-w-0`}>
                <div className="font-semibold">{t('orchestration.teams.handoffs')}</div>
                {detail.runs.length === 0 && <div className="text-sm text-gray-500">{t('orchestration.teams.no_runs')}</div>}
                {[...detail.runs].reverse().map(r => (
                  <div key={r.id} className={`rounded-lg border p-2 text-xs ${ROLE_STYLE[r.status === 'superseded' ? 'pending' : r.status]}`}>
                    <div className="flex items-center justify-between gap-2">
                      <span className="font-medium text-sm">{r.label}</span>
                      <span>{t(`orchestration.teams.run_${r.status}`)} · <span className="font-mono">{short(r.sha)}</span> · {t('orchestration.attempt')} {r.attempt}</span>
                    </div>
                    {r.notes && <div className="mt-1 whitespace-pre-wrap">{r.notes}</div>}
                    {r.logTail && (
                      <details className="mt-1">
                        <summary className="cursor-pointer text-gray-500">{t('orchestration.teams.log')}</summary>
                        <pre className="mt-1 text-[11px] bg-black/5 dark:bg-black/30 p-2 rounded max-h-32 overflow-auto whitespace-pre-wrap">{r.logTail}</pre>
                      </details>
                    )}
                  </div>
                ))}
                {(task.questions || []).filter(q => q.answer).map(q => (
                  <QuestionCard key={q.id} question={q} busy={busy} onAnswer={answer} />
                ))}
              </div>
            </div>
          </>
        )}
      </div>
    </div>
  );
}

export default Teams;
