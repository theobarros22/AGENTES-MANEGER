import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AlertTriangle, ArrowUp, FolderGit2, Loader2, Trash2 } from 'lucide-react';
import { central, Conversation, errorText, formatTokens, ProjectView } from './api';

interface Props {
    conversationId: string | null;
    draft?: { text: string; projectId: string | null; model: string } | null;
    projects: ProjectView[];
    models: { id: string; name: string }[];
    defaultModel: string;
    onChanged: (conv: Conversation | null) => void;
}

/** Conversa com um modelo do gateway, com tokens e tempo de cada resposta. */
export default function ChatPanel({ conversationId, draft, projects, models, defaultModel, onChanged }: Props) {
    const { t } = useTranslation();
    const [conv, setConv] = useState<Conversation | null>(null);
    const [text, setText] = useState('');
    const [model, setModel] = useState(defaultModel);
    const [projectId, setProjectId] = useState<string | null>(null);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const bottomRef = useRef<HTMLDivElement>(null);
    const sentDraft = useRef<unknown>(null);

    const convRef = useRef<Conversation | null>(null);
    convRef.current = conv;

    useEffect(() => {
        setError(null);
        if (!conversationId) {
            setConv(null);
            return;
        }
        // A conversa acabou de ser criada aqui: já temos o conteúdo.
        if (convRef.current?.id === conversationId) return;
        central<{ conversation: Conversation }>('conversation_get', { id: conversationId })
            .then(r => {
                setConv(r.conversation);
                setModel(r.conversation.model);
                setProjectId(r.conversation.project_id ?? null);
            })
            .catch(e => setError(errorText(e)));
    }, [conversationId]);

    useEffect(() => {
        if (!model && defaultModel) setModel(defaultModel);
    }, [defaultModel, model]);

    useEffect(() => {
        bottomRef.current?.scrollIntoView({ behavior: 'smooth' });
    }, [conv?.messages.length, busy]);

    const send = async (body: string, opts?: { model?: string; projectId?: string | null; fresh?: boolean }) => {
        const msg = body.trim();
        const useModel = opts?.model || model;
        if (!msg || busy) return;
        if (!useModel) {
            setError(t('central.chat.pick_model', 'Escolha um modelo.'));
            return;
        }
        setBusy(true);
        setError(null);
        const base = opts?.fresh ? null : conv;
        // Mostra a mensagem do usuário na hora.
        setConv(prev => {
            const current = opts?.fresh ? null : prev;
            const pending = { role: 'user' as const, content: msg, at: Date.now() };
            return current
                ? { ...current, messages: [...current.messages, pending] }
                : { id: '', title: msg.slice(0, 60), model: useModel, project_id: opts?.projectId ?? projectId, created_at: Date.now(), updated_at: Date.now(), messages: [pending] };
        });
        setText('');
        try {
            const r = await central<{ conversation: Conversation }>('conversation_send', {
                id: base?.id || undefined,
                text: msg,
                model: useModel,
                project_id: base ? undefined : (opts?.projectId ?? projectId) || undefined,
            });
            setConv(r.conversation);
            onChanged(r.conversation);
        } catch (e) {
            setError(errorText(e));
            setText(msg);
            setConv(base);
        } finally {
            setBusy(false);
        }
    };

    // Pedido feito na tela inicial: abre uma conversa nova e envia.
    useEffect(() => {
        if (draft && sentDraft.current !== draft) {
            sentDraft.current = draft;
            setModel(draft.model || defaultModel);
            setProjectId(draft.projectId);
            void send(draft.text, { model: draft.model || defaultModel, projectId: draft.projectId, fresh: true });
        }
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [draft]);

    const remove = async () => {
        if (!conv?.id) return;
        await central('conversation_delete', { id: conv.id }).catch(() => undefined);
        setConv(null);
        onChanged(null);
    };

    const project = projects.find(p => p.id === (conv?.project_id ?? projectId));
    const total = conv?.messages.reduce((n, m) => n + (m.usage?.total_tokens ?? 0), 0) ?? 0;

    return (
        <div className="flex flex-col h-full min-h-0">
            <div className="flex items-center gap-3 px-5 py-3 border-b border-gray-200 dark:border-base-300">
                <div className="min-w-0 flex-1">
                    <div className="font-semibold text-gray-900 dark:text-white truncate">
                        {conv?.title || t('central.chat.new', 'Nova conversa')}
                    </div>
                    <div className="flex items-center gap-2 text-xs text-gray-500 mt-0.5">
                        {project && (
                            <span className="inline-flex items-center gap-1">
                                <FolderGit2 size={12} /> {project.name}
                                {project.branch ? ` · ${project.branch}` : ''}
                            </span>
                        )}
                        {conv?.id && <span>{conv.messages.length} {t('central.chat.messages', 'mensagens')}</span>}
                    </div>
                </div>
                <div className="text-right text-xs font-mono text-gray-500 px-3 py-1 rounded-md bg-gray-100 dark:bg-base-200">
                    <div>{formatTokens(total)} tok</div>
                    <div>{model || '—'}</div>
                </div>
                {conv?.id && (
                    <button onClick={remove} title={t('central.chat.delete', 'Apagar conversa')} className="p-2 rounded-md text-gray-500 hover:text-red-500 hover:bg-gray-100 dark:hover:bg-base-200">
                        <Trash2 size={16} />
                    </button>
                )}
            </div>

            <div className="flex-1 min-h-0 overflow-y-auto px-5 py-4 space-y-4">
                {!conv && !busy && (
                    <div className="text-sm text-gray-500 max-w-xl">
                        {t('central.chat.empty', 'Escreva um pedido abaixo. Se escolher um projeto, o modelo recebe o nome, a branch, os arquivos da raiz e o README dele como contexto.')}
                    </div>
                )}
                {conv?.messages.map((m, i) => (
                    <div key={i} className={m.role === 'user' ? 'flex justify-end' : 'flex justify-start'}>
                        <div className={
                            m.role === 'user'
                                ? 'max-w-[80%] rounded-2xl px-4 py-2.5 bg-blue-600 text-white whitespace-pre-wrap text-sm'
                                : m.role === 'error'
                                    ? 'max-w-[80%] rounded-2xl px-4 py-2.5 border border-red-300 dark:border-red-900 text-red-600 dark:text-red-400 text-sm flex gap-2'
                                    : 'max-w-[85%] rounded-2xl px-4 py-2.5 bg-gray-100 dark:bg-base-200 text-gray-900 dark:text-gray-100 whitespace-pre-wrap text-sm'
                        }>
                            {m.role === 'error' && <AlertTriangle size={16} className="shrink-0 mt-0.5" />}
                            <div className="min-w-0 break-words">{m.content}</div>
                            {m.role === 'assistant' && (m.usage || m.duration_ms) && (
                                <div className="mt-2 text-[11px] font-mono text-gray-500">
                                    {m.model}
                                    {m.usage ? ` · ${formatTokens(m.usage.prompt_tokens)} → ${formatTokens(m.usage.completion_tokens)} tok` : ''}
                                    {m.duration_ms ? ` · ${(m.duration_ms / 1000).toFixed(1)} s` : ''}
                                </div>
                            )}
                        </div>
                    </div>
                ))}
                {busy && (
                    <div className="flex items-center gap-2 text-sm text-gray-500">
                        <Loader2 size={14} className="animate-spin" /> {t('central.chat.thinking', 'O modelo está respondendo…')}
                    </div>
                )}
                <div ref={bottomRef} />
            </div>

            <div className="px-5 pb-5 pt-2">
                {error && <div className="mb-2 text-sm text-red-500">{error}</div>}
                <div className="rounded-xl border border-gray-200 dark:border-base-300 bg-white dark:bg-base-100 focus-within:border-blue-500">
                    <textarea
                        value={text}
                        onChange={e => setText(e.target.value)}
                        onKeyDown={e => {
                            if (e.key === 'Enter' && !e.shiftKey) {
                                e.preventDefault();
                                void send(text);
                            }
                        }}
                        rows={3}
                        placeholder={t('central.chat.placeholder', 'Peça algo ao modelo. Enter envia, Shift+Enter quebra a linha.')}
                        className="w-full resize-none bg-transparent px-4 pt-3 text-sm outline-none text-gray-900 dark:text-gray-100"
                    />
                    <div className="flex items-center gap-2 px-3 pb-2">
                        <select value={model} onChange={e => setModel(e.target.value)} className="select select-xs select-bordered max-w-[220px]">
                            {!model && <option value="">{t('central.chat.model', 'Modelo')}</option>}
                            {models.map(m => <option key={m.id} value={m.id}>{m.name}</option>)}
                            {model && !models.some(m => m.id === model) && <option value={model}>{model}</option>}
                        </select>
                        <select
                            value={projectId ?? ''}
                            disabled={!!conv?.id}
                            onChange={e => setProjectId(e.target.value || null)}
                            className="select select-xs select-bordered max-w-[220px]"
                            title={conv?.id ? t('central.chat.project_locked', 'O projeto é definido ao criar a conversa.') : ''}
                        >
                            <option value="">{t('central.chat.no_project', 'Sem projeto')}</option>
                            {projects.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
                        </select>
                        <div className="flex-1" />
                        <button
                            onClick={() => void send(text)}
                            disabled={busy || !text.trim()}
                            className="h-8 w-8 rounded-full bg-blue-600 text-white flex items-center justify-center disabled:opacity-40"
                            aria-label={t('central.chat.send', 'Enviar')}
                        >
                            {busy ? <Loader2 size={14} className="animate-spin" /> : <ArrowUp size={16} />}
                        </button>
                    </div>
                </div>
            </div>
        </div>
    );
}
