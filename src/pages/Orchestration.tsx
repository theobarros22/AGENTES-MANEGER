import { useCallback, useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { GitBranch, GitCommit, Play, RefreshCw, CheckCircle2, XCircle, Clock, FolderGit2, Plus } from 'lucide-react';
import { showToast } from '../components/common/ToastContainer';

import {
  ACTIVE, STAGE_STYLE, call, short,
  type NextAction, type PausedTask, type Project, type Question, type TaskView,
} from './orchestration/shared';
import { QuotaPauses, QuotaSettings } from './orchestration/QuotaPauses';
import CompareAgents from './orchestration/CompareAgents';
import Teams from './orchestration/Teams';
import { PendingQuestions, QuestionCard } from './orchestration/Questions';

type View = 'tasks' | 'compare' | 'teams';
const VIEWS: View[] = ['tasks', 'compare', 'teams'];
const VIEW_LABEL: Record<View, string> = {
  tasks: 'orchestration.tab_tasks',
  compare: 'orchestration.compare.tab',
  teams: 'orchestration.teams.tab',
};

function Field({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <label className="form-control w-full">
      <span className="label-text text-xs text-gray-500 mb-1">{label}</span>
      {children}
    </label>
  );
}

function Orchestration() {
  const { t } = useTranslation();
  const [projects, setProjects] = useState<Project[]>([]);
  const [tasks, setTasks] = useState<TaskView[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<TaskView | null>(null);
  const [busy, setBusy] = useState(false);
  const [view, setView] = useState<View>(() => {
    const saved = localStorage.getItem('orq_view') as View | null;
    return saved && VIEWS.includes(saved) ? saved : 'tasks';
  });
  const [questions, setQuestions] = useState<Question[]>([]);
  const [paused, setPaused] = useState<PausedTask[]>([]);
  const [actor, setActor] = useState(() => localStorage.getItem('orq_actor') || 'operador');
  const [projectForm, setProjectForm] = useState({
    name: '', repoPath: '', baseRef: 'HEAD', verifyCommand: '', executorCommand: '',
  });
  const [taskForm, setTaskForm] = useState({ projectId: '', title: '', brief: '' });

  const refresh = useCallback(async () => {
    try {
      const list = await call<{ projects: Project[]; tasks: TaskView[]; questions?: Question[]; quotaPaused?: PausedTask[] }>({ action: 'list' });
      setProjects(list.projects);
      setTasks(list.tasks);
      setQuestions(list.questions || []);
      setPaused(list.quotaPaused || []);
      if (selectedId) {
        setDetail(await call<TaskView>({ action: 'get_task', taskId: selectedId }));
      }
    } catch (e) {
      showToast(String(e), 'error');
    }
  }, [selectedId]);

  useEffect(() => { refresh(); }, [refresh]);

  const anyActive = tasks.some(task => ACTIVE.includes(task.stage));
  const anyPaused = paused.length > 0;
  useEffect(() => {
    if (!anyActive && !anyPaused) return;
    // Paused tasks resume by themselves when the quota renews: keep the list fresh, slowly.
    const timer = setInterval(refresh, anyActive ? 1500 : 30000);
    return () => clearInterval(timer);
  }, [anyActive, refresh]);

  useEffect(() => { localStorage.setItem('orq_actor', actor); }, [actor]);
  useEffect(() => { localStorage.setItem('orq_view', view); }, [view]);
  useEffect(() => {
    if (!taskForm.projectId && projects[0]) setTaskForm(f => ({ ...f, projectId: projects[0].id }));
  }, [projects, taskForm.projectId]);

  const run = async (payload: Record<string, unknown>, ok?: string) => {
    setBusy(true);
    try {
      const result = await call<{ duplicate?: boolean }>(payload);
      if (result && result.duplicate) showToast(t('orchestration.duplicate'), 'info');
      else if (ok) showToast(ok, 'success');
      await refresh();
    } catch (e) {
      showToast(String(e), 'error');
    } finally {
      setBusy(false);
    }
  };

  const doAction = (task: TaskView, a: NextAction) => {
    const base = { taskId: task.id, actor };
    switch (a.action) {
      case 'decide':
        return run({ ...base, action: 'decide', choice: a.choice, sha: a.sha });
      case 'integrate':
        return run({ ...base, action: 'integrate', sha: a.sha });
      case 'retry':
        return run({ ...base, action: 'retry', attempt: a.attempt });
      case 'pick_winner':
        return run({ ...base, action: 'pick_winner', comparisonId: a.comparisonId, sha: a.sha });
      case 'answer_question':
        return undefined; // answered on the question card
      case 'resume_quota':
        return run({ ...base, action: 'resume_quota' }, t('orchestration.quota.resumed'));
      default:
        return run({ ...base, action: a.action });
    }
  };

  const projectName = useMemo(
    () => Object.fromEntries(projects.map(p => [p.id, p.name])),
    [projects],
  );

  const delivery = detail?.currentDelivery;
  const check = delivery?.check;

  return (
    <div className="h-full w-full overflow-y-auto">
      <div className="p-5 space-y-4 max-w-7xl mx-auto">
        <div className="flex items-center justify-between flex-wrap gap-2">
          <div>
            <h1 className="text-2xl font-bold text-gray-900 dark:text-base-content">{t('orchestration.title')}</h1>
            <p className="text-sm text-gray-500">{t('orchestration.subtitle')}</p>
          </div>
          <div className="flex items-center gap-2">
            <span className="text-xs text-gray-500">{t('orchestration.actor')}</span>
            <input className="input input-bordered input-sm border border-gray-200 dark:border-base-300 rounded-lg w-36" value={actor} onChange={e => setActor(e.target.value)} />
            <button className="btn btn-sm btn-ghost" onClick={refresh} title={t('orchestration.refresh')}>
              <RefreshCw className="w-4 h-4" />
            </button>
          </div>
        </div>

        <div className="inline-flex p-0.5 rounded-full bg-gray-100 dark:bg-base-200 text-sm" role="tablist">
          {VIEWS.map(v => (
            <button
              key={v}
              role="tab"
              aria-selected={view === v}
              onClick={() => setView(v)}
              className={`px-4 py-1 rounded-full transition-colors ${view === v ? 'bg-white dark:bg-base-100 shadow-sm font-medium text-gray-900 dark:text-base-content' : 'text-gray-500 hover:text-gray-700 dark:hover:text-gray-300'}`}
            >
              {t(VIEW_LABEL[v])}
            </button>
          ))}
        </div>

        {/* The Teams tab shows each card inside its team, next to the hand-off chain. */}
        <PendingQuestions
          questions={view === 'teams' ? [] : questions}
          busy={busy}
          onAnswer={(q, answer) => run({ action: 'answer_question', taskId: q.taskId, questionId: q.id, answer, actor }, t('orchestration.questions.sent'))}
        />

        <QuotaPauses paused={paused} actor={actor} onChanged={refresh} />

        {view === 'compare' ? (
          <CompareAgents projects={projects} actor={actor} />
        ) : view === 'teams' ? (
          <Teams projects={projects} actor={actor} onChanged={refresh} />
        ) : (
        <div className="grid grid-cols-1 lg:grid-cols-3 gap-4">
          {/* Left column: setup + queue */}
          <div className="space-y-4">
            <details className="bg-white dark:bg-base-100 rounded-xl p-4 shadow-sm border border-gray-100 dark:border-base-200" open={projects.length === 0}>
              <summary className="cursor-pointer font-semibold flex items-center gap-2">
                <FolderGit2 className="w-4 h-4" /> {t('orchestration.new_project')}
              </summary>
              <div className="space-y-2 mt-3">
                <Field label={t('orchestration.project_name')}>
                  <input className="input input-bordered input-sm border border-gray-200 dark:border-base-300 rounded-lg" value={projectForm.name} onChange={e => setProjectForm({ ...projectForm, name: e.target.value })} />
                </Field>
                <Field label={t('orchestration.repo_path')}>
                  <input className="input input-bordered input-sm border border-gray-200 dark:border-base-300 rounded-lg font-mono" value={projectForm.repoPath} onChange={e => setProjectForm({ ...projectForm, repoPath: e.target.value })} />
                </Field>
                <Field label={t('orchestration.base_ref')}>
                  <input className="input input-bordered input-sm border border-gray-200 dark:border-base-300 rounded-lg font-mono" value={projectForm.baseRef} onChange={e => setProjectForm({ ...projectForm, baseRef: e.target.value })} />
                </Field>
                <Field label={t('orchestration.verify_command')}>
                  <input className="input input-bordered input-sm border border-gray-200 dark:border-base-300 rounded-lg font-mono" value={projectForm.verifyCommand} onChange={e => setProjectForm({ ...projectForm, verifyCommand: e.target.value })} />
                </Field>
                <Field label={t('orchestration.executor_command')}>
                  <textarea className="textarea textarea-bordered textarea-sm border border-gray-200 dark:border-base-300 rounded-lg font-mono" rows={2} value={projectForm.executorCommand} onChange={e => setProjectForm({ ...projectForm, executorCommand: e.target.value })} />
                </Field>
                <p className="text-[11px] text-gray-500">{t('orchestration.executor_hint')}</p>
                <button
                  className="btn btn-sm w-full rounded-full bg-blue-500 hover:bg-blue-600 text-white border-none"
                  disabled={busy || !projectForm.name || !projectForm.repoPath || !projectForm.verifyCommand}
                  onClick={() => run({ action: 'create_project', ...projectForm }, t('orchestration.project_created'))}
                >
                  <Plus className="w-4 h-4" /> {t('orchestration.create_project')}
                </button>
              </div>
            </details>

            <QuotaSettings />

            {projects.length > 0 && (
              <div className="bg-white dark:bg-base-100 rounded-xl p-4 shadow-sm border border-gray-100 dark:border-base-200 space-y-2">
                <div className="font-semibold">{t('orchestration.new_task')}</div>
                <select className="select select-bordered select-sm border border-gray-200 dark:border-base-300 rounded-lg w-full" value={taskForm.projectId} onChange={e => setTaskForm({ ...taskForm, projectId: e.target.value })}>
                  {projects.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
                </select>
                <input className="input input-bordered input-sm border border-gray-200 dark:border-base-300 rounded-lg w-full" placeholder={t('orchestration.task_title')} value={taskForm.title} onChange={e => setTaskForm({ ...taskForm, title: e.target.value })} />
                <textarea className="textarea textarea-bordered textarea-sm border border-gray-200 dark:border-base-300 rounded-lg w-full" rows={2} placeholder={t('orchestration.task_brief')} value={taskForm.brief} onChange={e => setTaskForm({ ...taskForm, brief: e.target.value })} />
                <button
                  className="btn btn-sm w-full rounded-full bg-blue-500 hover:bg-blue-600 text-white border-none"
                  disabled={busy || !taskForm.title || !taskForm.projectId}
                  onClick={async () => {
                    await run({ action: 'create_task', ...taskForm, actor }, t('orchestration.task_created'));
                    setTaskForm(f => ({ ...f, title: '', brief: '' }));
                  }}
                >
                  <Plus className="w-4 h-4" /> {t('orchestration.add_to_queue')}
                </button>
              </div>
            )}

            <div className="space-y-2">
              {tasks.length === 0 && (
                <div className="text-sm text-gray-500 text-center py-6">{t('orchestration.empty')}</div>
              )}
              {tasks.map(task => (
                <button
                  key={task.id}
                  onClick={() => setSelectedId(task.id)}
                  className={`w-full text-left bg-white dark:bg-base-100 rounded-xl p-3 shadow-sm border transition-colors ${selectedId === task.id ? 'border-primary' : 'border-gray-100 dark:border-base-200 hover:border-gray-300'}`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-medium truncate">{task.title}</span>
                    <span className={`px-2 py-0.5 rounded-full text-[11px] whitespace-nowrap ${STAGE_STYLE[task.stage]}`}>{task.stageLabel}</span>
                  </div>
                  <div className="text-xs text-gray-500 mt-1">
                    {projectName[task.projectId]} · {t('orchestration.attempt')} {task.attempt || '—'}
                  </div>
                  {task.waitingReason && (
                    <div className="text-xs text-gray-600 dark:text-gray-400 mt-1 flex items-start gap-1">
                      <Clock className="w-3 h-3 mt-0.5 shrink-0" /> <span>{task.waitingReason}</span>
                    </div>
                  )}
                </button>
              ))}
            </div>
          </div>

          {/* Right: task card */}
          <div className="lg:col-span-2">
            {!detail ? (
              <div className="bg-white dark:bg-base-100 rounded-xl p-10 shadow-sm border border-gray-100 dark:border-base-200 text-center text-gray-500 text-sm">
                {t('orchestration.select_task')}
              </div>
            ) : (
              <div className="space-y-4">
                <div className="bg-white dark:bg-base-100 rounded-xl p-4 shadow-sm border border-gray-100 dark:border-base-200">
                  <div className="flex items-start justify-between gap-3 flex-wrap">
                    <div>
                      <div className="text-lg font-semibold">{detail.title}</div>
                      <div className="text-xs text-gray-500">{projectName[detail.projectId]} · {detail.id}</div>
                    </div>
                    <span className={`px-3 py-1 rounded-full text-sm ${STAGE_STYLE[detail.stage]}`}>{detail.stageLabel}</span>
                  </div>
                  <div className="grid grid-cols-2 md:grid-cols-4 gap-3 mt-4 text-sm">
                    <div><div className="text-xs text-gray-500">{t('orchestration.attempt')}</div><div className="font-medium">{detail.attempt || '—'}</div></div>
                    <div className="col-span-1 md:col-span-3"><div className="text-xs text-gray-500">{t('orchestration.executor')}</div><div className="font-mono text-xs truncate" title={detail.executor}>{detail.executor === 'external' ? t('orchestration.external_executor') : t('orchestration.test_executor')}</div></div>
                    <div className="col-span-2 md:col-span-4"><div className="text-xs text-gray-500">{t('orchestration.waiting')}</div><div>{detail.waitingReason || '—'}</div></div>
                  </div>
                  {detail.worktree && (
                    <div className="mt-3 grid grid-cols-1 md:grid-cols-3 gap-2 text-xs font-mono">
                      <div className="flex items-center gap-1"><GitBranch className="w-3 h-3" />{detail.worktree.branch}</div>
                      <div>{t('orchestration.base_sha')}: {short(detail.worktree.baseSha)}</div>
                      <div>
                        {t('orchestration.branch_head')}: {short(detail.branchHead)}
                        {detail.worktreeDirty && <span className="ml-1 text-orange-600">({t('orchestration.dirty')})</span>}
                      </div>
                      <div className="md:col-span-3 text-gray-500 truncate" title={detail.worktree.path}>{detail.worktree.path}</div>
                    </div>
                  )}
                  <div className="flex flex-wrap gap-2 mt-4">
                    {detail.nextActions.length === 0 && <span className="text-xs text-gray-500">{t('orchestration.no_action')}</span>}
                    {detail.nextActions.filter(a => a.action !== 'answer_question').map(a => (
                      <button
                        key={`${a.action}-${a.choice || ''}`}
                        disabled={busy}
                        onClick={() => doAction(detail, a)}
                        className={`btn btn-sm px-4 rounded-full font-medium shadow-sm ${a.choice === 'approve' || a.action === 'integrate' || a.action === 'start' ? 'bg-blue-500 hover:bg-blue-600 text-white border-none' : a.choice === 'request_changes' ? 'bg-amber-500 hover:bg-amber-600 text-white border-none' : a.action === 'retry' ? 'bg-orange-500 hover:bg-orange-600 text-white border-none' : 'bg-white dark:bg-base-200 border border-gray-300 dark:border-base-300 hover:bg-gray-50'}`}
                      >
                        {a.action === 'start' && <Play className="w-4 h-4" />}
                        {a.label}{a.sha ? ` ${short(a.sha)}` : ''}
                      </button>
                    ))}
                  </div>
                  {detail.questions?.filter(q => !q.answer).map(q => (
                    <div key={q.id} className="mt-3">
                      <QuestionCard question={q} busy={busy} onAnswer={(qq, answer) => run({ action: 'answer_question', taskId: detail.id, questionId: qq.id, answer, actor }, t('orchestration.questions.sent'))} />
                    </div>
                  ))}
                </div>

                {delivery && (
                  <div className="bg-white dark:bg-base-100 rounded-xl p-4 shadow-sm border border-gray-100 dark:border-base-200 space-y-3">
                    <div className="font-semibold flex items-center gap-2"><GitCommit className="w-4 h-4" />{t('orchestration.delivery')} · {t('orchestration.attempt')} {delivery.attempt}</div>
                    <div className="grid grid-cols-1 md:grid-cols-2 gap-2 text-sm">
                      <div><span className="text-xs text-gray-500">{t('orchestration.delivered_sha')}:</span> <span className="font-mono">{short(delivery.headSha)}</span></div>
                      <div><span className="text-xs text-gray-500">{t('orchestration.base_sha')}:</span> <span className="font-mono">{short(delivery.baseSha)}</span></div>
                      <div className="md:col-span-2"><span className="text-xs text-gray-500">{t('orchestration.summary')}:</span> {delivery.summary}</div>
                      <div><span className="text-xs text-gray-500">{t('orchestration.claimed')}:</span> {delivery.claimedStatus || '—'}</div>
                      <div><span className="text-xs text-gray-500">{t('orchestration.files')}:</span> <span className="font-mono text-xs">{delivery.changedFiles.join(', ')}</span></div>
                    </div>
                    {check && (
                      <div className={`rounded-lg p-3 text-sm border ${check.status === 'passed' ? 'border-emerald-300 bg-emerald-50 dark:bg-emerald-900/20' : check.status === 'running' ? 'border-indigo-300 bg-indigo-50 dark:bg-indigo-900/20' : 'border-red-300 bg-red-50 dark:bg-red-900/20'}`}>
                        <div className="flex items-center gap-2 font-medium">
                          {check.status === 'passed' ? <CheckCircle2 className="w-4 h-4 text-emerald-600" /> : check.status === 'running' ? <Clock className="w-4 h-4" /> : <XCircle className="w-4 h-4 text-red-600" />}
                          {t('orchestration.check')}: {t(`orchestration.check_${check.status}`)}
                        </div>
                        <div className="grid grid-cols-2 md:grid-cols-4 gap-2 mt-2 text-xs">
                          <div>{t('orchestration.tested_sha')}: <span className="font-mono">{short(check.testedSha)}</span></div>
                          <div>{t('orchestration.exit_code')}: {check.exitCode ?? '—'}{check.timedOut ? ' (timeout)' : ''}</div>
                          <div>{t('orchestration.duration')}: {check.durationMs} ms</div>
                          <div className="col-span-2 md:col-span-4">{t('orchestration.integrity')}: {check.integrity}</div>
                          <div className="col-span-2 md:col-span-4 font-mono text-gray-500 truncate" title={check.logRef}>{check.logRef}</div>
                        </div>
                        {detail.checkLogTail && <pre className="mt-2 text-[11px] bg-black/5 dark:bg-black/30 p-2 rounded max-h-40 overflow-auto whitespace-pre-wrap">{detail.checkLogTail}</pre>}
                      </div>
                    )}
                    {delivery.pending.length > 0 && (
                      <ul className="text-xs list-disc pl-5 text-orange-700 dark:text-orange-300">
                        {delivery.pending.map((p, i) => <li key={i}>{p}</li>)}
                      </ul>
                    )}
                    {detail.diff && (
                      <details>
                        <summary className="cursor-pointer text-sm">{t('orchestration.diff')} <span className="text-xs text-gray-500 font-mono">{delivery.diffStat.split('\n').pop()}</span></summary>
                        <pre className="mt-2 text-[11px] bg-black/5 dark:bg-black/30 p-2 rounded max-h-80 overflow-auto">
                          {detail.diff.split('\n').map((line, i) => (
                            <div key={i} className={line.startsWith('+') && !line.startsWith('+++') ? 'text-emerald-700 dark:text-emerald-400' : line.startsWith('-') && !line.startsWith('---') ? 'text-red-700 dark:text-red-400' : ''}>{line || ' '}</div>
                          ))}
                        </pre>
                      </details>
                    )}
                  </div>
                )}

                {detail.events && (
                  <div className="bg-white dark:bg-base-100 rounded-xl p-4 shadow-sm border border-gray-100 dark:border-base-200">
                    <div className="font-semibold mb-2">{t('orchestration.timeline')}</div>
                    <ol className="space-y-1 text-xs">
                      {[...detail.events].reverse().map(e => (
                        <li key={e.seq} className="flex gap-2">
                          <span className="text-gray-400 font-mono w-8 shrink-0">#{e.seq}</span>
                          <span className="text-gray-500 w-36 shrink-0">{new Date(e.at).toLocaleString()}</span>
                          <span className={`px-1.5 rounded ${STAGE_STYLE[e.to]}`}>{e.to}</span>
                          <span className="flex-1">{e.reason} <span className="text-gray-400">· {e.actor}</span></span>
                        </li>
                      ))}
                    </ol>
                  </div>
                )}
              </div>
            )}
          </div>
        </div>
        )}
      </div>
    </div>
  );
}

export default Orchestration;
