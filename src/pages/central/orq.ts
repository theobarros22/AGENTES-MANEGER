import { useCallback, useEffect, useState } from 'react';
import { ACTIVE, call, Project as OrqProject, Question, SplitView, TaskView } from '../orchestration/shared';
import { samePath } from './agentTask';
import type { ProjectView } from './api';

export interface OrqData {
    projects: OrqProject[];
    tasks: TaskView[];
    questions: Question[];
    splits: SplitView[];
}

const EMPTY: OrqData = { projects: [], tasks: [], questions: [], splits: [] };

/** Lista da orquestração, atualizada sozinha enquanto há tarefa rodando ou pergunta aberta. */
export function useOrchestration() {
    const [data, setData] = useState<OrqData>(EMPTY);
    const [error, setError] = useState<string | null>(null);
    const refresh = useCallback(async () => {
        try {
            const list = await call<Partial<OrqData>>({ action: 'list' });
            setData({ projects: list.projects ?? [], tasks: list.tasks ?? [], questions: list.questions ?? [], splits: list.splits ?? [] });
            setError(null);
        } catch (e) {
            setError(String(e));
        }
    }, []);
    useEffect(() => { void refresh(); }, [refresh]);
    const busy = data.tasks.some(t => ACTIVE.includes(t.stage)) || data.splits.some(s => s.status === 'planning' || s.status === 'merging');
    useEffect(() => {
        const timer = setInterval(refresh, busy ? 2000 : 15000);
        return () => clearInterval(timer);
    }, [busy, refresh]);
    return { ...data, error, refresh };
}

export function orqProjectFor(project: ProjectView, orqProjects: OrqProject[]): OrqProject | undefined {
    return orqProjects.find(o => samePath(o.repoRoot, project.path));
}

/** Tarefas de um projeto da Central, mais recentes primeiro. */
export function tasksFor(project: ProjectView, data: OrqData): TaskView[] {
    const ids = data.projects.filter(o => samePath(o.repoRoot, project.path)).map(o => o.id);
    return data.tasks.filter(t => ids.includes(t.projectId)).slice().reverse();
}

export function questionsFor(project: ProjectView, data: OrqData): Question[] {
    const taskIds = new Set(tasksFor(project, data).map(t => t.id));
    return data.questions.filter(q => !q.answer && q.taskId && taskIds.has(q.taskId));
}

const OPEN_STAGES = ['queued', 'running', 'verifying', 'in_review', 'fixing', 'ready', 'uncertain', 'team_review', 'waiting_user'];

export function projectStats(project: ProjectView, data: OrqData) {
    const tasks = tasksFor(project, data);
    return {
        running: tasks.filter(t => ACTIVE.includes(t.stage)).length,
        open: tasks.filter(t => OPEN_STAGES.includes(t.stage)).length,
        review: tasks.filter(t => t.stage === 'in_review' || t.stage === 'ready').length,
        questions: questionsFor(project, data).length,
        lastTaskAt: tasks.reduce((m, t) => Math.max(m, t.updatedAt ?? 0), 0),
    };
}

/** Divisões de um projeto, mais recentes primeiro. */
export function splitsFor(project: ProjectView, data: OrqData): SplitView[] {
    const ids = data.projects.filter(o => samePath(o.repoRoot, project.path)).map(o => o.id);
    return data.splits.filter(s => ids.includes(s.projectId)).slice().sort((a, b) => b.createdAt - a.createdAt);
}
