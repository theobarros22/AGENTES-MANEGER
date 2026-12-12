import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ArrowLeft, FolderGit2, GitBranch, Github, MessageSquare, MessageSquarePlus } from 'lucide-react';
import { call, Question } from '../orchestration/shared';
import { QuestionCard } from '../orchestration/Questions';
import { ConversationSummary, errorText, formatTokens, ProjectView, timeAgo } from './api';
import AgentPanel from './AgentPanel';
import { OrqData, projectStats, questionsFor, splitsFor } from './orq';
import SplitCard from './SplitCard';

interface Props {
    project: ProjectView;
    projects: ProjectView[];
    conversations: ConversationSummary[];
    orq: OrqData & { refresh: () => Promise<void> };
    draft?: { text: string; projectId: string | null } | null;
    onBack: () => void;
    onOpenChat: (conversationId: string) => void;
    onNewChat: (projectId: string) => void;
}

/**
 * Página de um projeto na Central: estado do repositório, perguntas dos agentes, pedido de tarefa
 * (um agente, comparar ou equipe) e o andamento das tarefas e conversas deste projeto.
 */
export default function ProjectPage({ project, projects, conversations, orq, draft, onBack, onOpenChat, onNewChat }: Props) {
    const { t } = useTranslation();
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const questions = questionsFor(project, orq);
    const stats = projectStats(project, orq);
    const chats = conversations.filter(c => c.project_id === project.id);
    const splits = splitsFor(project, orq);
    const [focus, setFocus] = useState<{ taskId: string; at: number } | null>(null);

    const answer = async (q: Question, text: string) => {
        setBusy(true);
        setError(null);
        try {
            await call({ action: 'answer_question', taskId: q.taskId, questionId: q.id, answer: text, actor: 'central' });
        } catch (e) {
            setError(errorText(e));
        } finally {
            setBusy(false);
            void orq.refresh();
        }
    };

    return (
        <div>
            <header className="px-6 pt-6 space-y-3 max-w-6xl">
                <button onClick={onBack} className="btn btn-xs btn-ghost -ml-2"><ArrowLeft size={12} /> {t('central.project.back', 'Todos os projetos')}</button>
                <div className="flex flex-wrap items-start gap-3">
                    <FolderGit2 size={22} className="text-blue-500 mt-1" />
                    <div className="min-w-0 flex-1">
                        <h1 className="text-xl font-semibold text-gray-900 dark:text-white">{project.name}</h1>
                        <div className="text-xs text-gray-500 break-all">{project.path}</div>
                        <div className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-xs text-gray-500">
                            {project.is_git && <span className="inline-flex items-center gap-1 font-mono"><GitBranch size={12} /> {project.branch} @ {project.head}</span>}
                            {project.github_repo && <span className="inline-flex items-center gap-1"><Github size={12} /> {project.github_repo}</span>}
                            {project.is_git && <span>{project.changed_files ? t('central.projects.changed_n', '{{count}} alterados', { count: project.changed_files }) : t('central.project.clean', 'sem alterações locais')}</span>}
                            {project.last_commit && <span className="truncate max-w-md">{project.last_commit}</span>}
                        </div>
                    </div>
                    <div className="flex gap-2 text-xs">
                        <span className="px-2 py-1 rounded bg-white dark:bg-base-100 border border-gray-200 dark:border-base-300">{t('central.projects.running_n', '{{count}} rodando', { count: stats.running })}</span>
                        <span className="px-2 py-1 rounded bg-white dark:bg-base-100 border border-gray-200 dark:border-base-300">{t('central.project.open_n', '{{count}} abertas', { count: stats.open })}</span>
                    </div>
                </div>
                {!project.is_git && (
                    <div className="text-sm text-amber-600 dark:text-amber-400">{t('central.project.needs_git', 'Os agentes trabalham em worktrees do git. Rode "git init" nesta pasta para pedir tarefas aqui.')}</div>
                )}
                {error && <div className="text-sm text-red-500">{error}</div>}
                {questions.length > 0 && (
                    <div className="space-y-2">
                        <div className="text-sm font-semibold text-gray-900 dark:text-white">{t('central.project.questions', 'Os agentes estão esperando sua resposta')}</div>
                        <div className="grid gap-2 lg:grid-cols-2">
                            {questions.map(q => <QuestionCard key={q.id} question={q} busy={busy} onAnswer={answer} showTask />)}
                        </div>
                    </div>
                )}
                {splits.length > 0 && (
                    <div className="space-y-2">
                        <div className="text-sm font-semibold text-gray-900 dark:text-white">{t('central.split.title', 'Tarefas divididas')}</div>
                        <div className="grid gap-2 lg:grid-cols-2">
                            {splits.slice(0, 4).map(s => (
                                <SplitCard key={s.id} split={s} onChanged={() => void orq.refresh()} onOpenTask={taskId => setFocus({ taskId, at: Date.now() })} />
                            ))}
                        </div>
                    </div>
                )}
            </header>

            <AgentPanel
                focus={focus}
                projects={projects}
                orq={orq}
                draft={draft}
                fixedProjectId={project.id}
                onOpenProjects={onBack}
            />

            <section className="px-6 pb-8 max-w-6xl space-y-2">
                <div className="flex items-center gap-2">
                    <div className="text-xs uppercase tracking-wide text-gray-500 flex-1">{t('central.project.chats', 'Conversas deste projeto')}</div>
                    <button onClick={() => onNewChat(project.id)} className="btn btn-xs"><MessageSquarePlus size={12} /> {t('central.chat.new', 'Nova conversa')}</button>
                </div>
                {chats.length === 0 && <div className="text-sm text-gray-500">{t('central.no_conversations', 'Nenhuma conversa ainda.')}</div>}
                <div className="grid gap-2 md:grid-cols-2">
                    {chats.map(c => (
                        <button key={c.id} onClick={() => onOpenChat(c.id)} className="flex items-center gap-2 text-left rounded-lg border border-gray-200 dark:border-base-300 bg-white dark:bg-base-100 px-3 py-2 hover:border-blue-500">
                            <MessageSquare size={14} className="text-gray-400" />
                            <span className="flex-1 truncate text-sm text-gray-900 dark:text-gray-100">{c.title}</span>
                            <span className="text-[11px] text-gray-500">{timeAgo(c.updated_at)} · {formatTokens(c.total_tokens)} tok</span>
                        </button>
                    ))}
                </div>
            </section>
        </div>
    );
}
