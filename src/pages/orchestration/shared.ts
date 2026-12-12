import { request as invoke } from '../../utils/request';

export type Stage =
  | 'queued' | 'running' | 'verifying' | 'in_review' | 'fixing'
  | 'ready' | 'integrated' | 'uncertain' | 'blocked' | 'discarded';

export interface Project {
  id: string;
  name: string;
  repoRoot: string;
  baseRef: string;
  verifyCommand: string;
  executorCommand: string;
}

export interface Check {
  testedSha: string;
  status: 'running' | 'passed' | 'failed' | 'timeout' | 'error';
  exitCode: number | null;
  timedOut: boolean;
  durationMs: number;
  integrity: string;
  logRef: string;
}

export interface Delivery {
  id: string;
  attempt: number;
  baseSha: string;
  headSha: string;
  summary: string;
  claimedStatus: string | null;
  changedFiles: string[];
  diffStat: string;
  pending: string[];
  check: Check | null;
}

export interface NextAction {
  action: 'start' | 'deliver' | 'retry' | 'decide' | 'integrate' | 'pick_winner';
  comparisonId?: string;
  label: string;
  choice?: 'approve' | 'request_changes';
  sha?: string | null;
  attempt?: number;
}

export interface TaskView {
  id: string;
  projectId: string;
  title: string;
  stage: Stage;
  stageLabel: string;
  attempt: number;
  executor: string;
  worktree: { path: string; branch: string; baseSha: string } | null;
  waitingReason: string;
  lastReason: string;
  nextActions: NextAction[];
  approvedSha: string | null;
  currentDelivery: Delivery | null;
  comparisonId?: string;
  candidateLabel?: string;
  decisions: { id: string; sha: string; actor: string; choice: string; at: number }[];
  // get_task only
  diff?: string;
  checkLogTail?: string;
  executorLogTail?: string;
  branchHead?: string | null;
  worktreeDirty?: boolean;
  events?: { seq: number; from: Stage | null; to: Stage; reason: string; actor: string; at: number }[];
}

export const STAGE_STYLE: Record<Stage, string> = {
  queued: 'bg-gray-100 text-gray-700 dark:bg-base-300 dark:text-gray-300',
  running: 'bg-blue-100 text-blue-700 dark:bg-blue-900/40 dark:text-blue-300',
  verifying: 'bg-indigo-100 text-indigo-700 dark:bg-indigo-900/40 dark:text-indigo-300',
  in_review: 'bg-amber-100 text-amber-800 dark:bg-amber-900/40 dark:text-amber-300',
  fixing: 'bg-orange-100 text-orange-800 dark:bg-orange-900/40 dark:text-orange-300',
  ready: 'bg-emerald-100 text-emerald-700 dark:bg-emerald-900/40 dark:text-emerald-300',
  integrated: 'bg-green-600 text-white',
  uncertain: 'bg-purple-100 text-purple-700 dark:bg-purple-900/40 dark:text-purple-300',
  blocked: 'bg-red-100 text-red-700 dark:bg-red-900/40 dark:text-red-300',
  discarded: 'bg-gray-100 text-gray-500 line-through dark:bg-base-300 dark:text-gray-500',
};

export const ACTIVE: Stage[] = ['running', 'verifying'];
export const short = (sha?: string | null) => (sha ? sha.slice(0, 10) : '—');
export const call = <T,>(payload: Record<string, unknown>) => invoke<T>('orchestration_command', { payload });

