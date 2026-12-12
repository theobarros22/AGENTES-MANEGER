import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { BellRing, CheckCircle2, ChevronDown, Loader2, RefreshCw, Send, Smartphone, Trash2, XCircle } from 'lucide-react';
import { errorText, openExternal, timeAgo } from './api';
import { request } from '../../utils/request';

interface EventView { key: string; title: string; enabled: boolean }
interface HistoryEntry { at: number; kind: string; title: string; project: string; channel: string; ok: boolean; error?: string }
export interface NotifyView {
    enabled: boolean;
    events: EventView[];
    telegram: { enabled: boolean; chat_id: string; token_hint?: string | null } | null;
    ntfy: { enabled: boolean; server: string; topic_hint?: string | null; has_access_token: boolean } | null;
    env_override: { telegram: boolean; ntfy: boolean; events: boolean };
    history: HistoryEntry[];
}
interface Chat { id: string; name: string; username?: string | null; type: string }

/** Chamada única dos avisos (comando Tauri `notifications_command` ou `POST /api/notifications`). */
export function notifications<T>(action: string, fields: Record<string, unknown> = {}): Promise<T> {
    return request<T>('notifications_command', { payload: { action, ...fields } });
}

function randomTopic(): string {
    const bytes = new Uint8Array(9);
    crypto.getRandomValues(bytes);
    return 'agentes-' + Array.from(bytes, b => b.toString(36).padStart(2, '0')).join('').slice(0, 14);
}

const CHANNEL_LABEL: Record<string, string> = { telegram: 'Telegram', ntfy: 'ntfy' };

function Toggle({ on, onChange, disabled, label }: { on: boolean; onChange: (v: boolean) => void; disabled?: boolean; label: string }) {
    return (
        <input type="checkbox" className="toggle toggle-sm toggle-primary" checked={on} disabled={disabled} aria-label={label} onChange={e => onChange(e.target.checked)} />
    );
}

function Steps({ title, children }: { title: string; children: React.ReactNode }) {
    const [open, setOpen] = useState(false);
    return (
        <div className="rounded-lg border border-gray-200 dark:border-base-300">
            <button onClick={() => setOpen(!open)} className="w-full flex items-center justify-between px-3 py-2 text-xs font-medium text-gray-700 dark:text-gray-300">
                {title}
                <ChevronDown size={14} className={open ? 'rotate-180' : ''} />
            </button>
            {open && <ol className="px-3 pb-3 space-y-1.5 text-xs text-gray-600 dark:text-gray-400 list-decimal list-inside">{children}</ol>}
        </div>
    );
}

/**
 * Avisos no celular: status das tarefas dos agentes por Telegram (bot próprio) ou ntfy.
 * Só status curto; nunca código, diff ou segredo.
 */
export default function NotificationsPanel() {
    const { t } = useTranslation();
    const [cfg, setCfg] = useState<NotifyView | null>(null);
    const [busy, setBusy] = useState<string | null>(null);
    const [error, setError] = useState<string | null>(null);
    const [notice, setNotice] = useState<string | null>(null);
    const [tgToken, setTgToken] = useState('');
    const [tgChat, setTgChat] = useState('');
    const [chats, setChats] = useState<Chat[] | null>(null);
    const [ntServer, setNtServer] = useState('https://ntfy.sh');
    const [ntTopic, setNtTopic] = useState('');
    const [ntToken, setNtToken] = useState('');

    const apply = useCallback((v: NotifyView) => {
        setCfg(v);
        setTgChat(v.telegram?.chat_id ?? '');
        if (v.ntfy?.server) setNtServer(v.ntfy.server);
    }, []);

    useEffect(() => {
        notifications<NotifyView>('get').then(apply).catch(e => setError(errorText(e)));
    }, [apply]);

    const run = async (key: string, fn: () => Promise<void>) => {
        setBusy(key);
        setError(null);
        setNotice(null);
        try {
            await fn();
        } catch (e) {
            setError(errorText(e));
        } finally {
            setBusy(null);
        }
    };

    const save = (key: string, fields: Record<string, unknown>, after?: () => void) =>
        run(key, async () => {
            apply(await notifications<NotifyView>('save', fields));
            after?.();
        });

    const sendTest = (channel?: string) => run(`test-${channel ?? 'all'}`, async () => {
        const r = await notifications<{ results: HistoryEntry[]; config: NotifyView }>('test', channel ? { channel } : {});
        apply(r.config);
        const failed = r.results.filter(x => !x.ok);
        if (failed.length) setError(failed.map(f => `${CHANNEL_LABEL[f.channel] ?? f.channel}: ${f.error}`).join('\n'));
        else setNotice(t('central.notify.test_ok', 'Mensagem de teste enviada. Confira o celular.'));
    });

    const findChats = () => run('chats', async () => {
        const r = await notifications<{ bot: string; chats: Chat[] }>('telegram_chats', tgToken.trim() ? { bot_token: tgToken.trim() } : {});
        setChats(r.chats);
        if (r.chats.length === 1) setTgChat(r.chats[0].id);
    });

    if (!cfg) {
        return (
            <div className="p-6 text-sm text-gray-500 flex items-center gap-2">
                {error ? <span className="text-red-500">{error}</span> : <><Loader2 size={14} className="animate-spin" /> {t('common.loading', 'Carregando…')}</>}
            </div>
        );
    }

    const anyChannel = !!cfg.telegram || !!cfg.ntfy || cfg.env_override.telegram || cfg.env_override.ntfy;
    const card = 'rounded-xl border border-gray-200 dark:border-base-300 bg-white dark:bg-base-100 p-5 space-y-4';

    return (
        <div className="p-6 space-y-6 max-w-4xl">
            <section className={card}>
                <div className="flex items-center gap-3">
                    <Smartphone size={22} />
                    <div className="flex-1">
                        <div className="font-semibold text-gray-900 dark:text-white">{t('central.notify.title', 'Avisos no celular')}</div>
                        <div className="text-xs text-gray-500">
                            {t('central.notify.desc', 'Receba o andamento das tarefas dos agentes: projeto, tarefa e o que aconteceu. Nunca vai código, diff ou senha. Os tokens ficam cifrados neste computador.')}
                        </div>
                    </div>
                    <label className="flex items-center gap-2 text-sm text-gray-700 dark:text-gray-300">
                        {cfg.enabled ? t('central.notify.on', 'Ligado') : t('central.notify.off', 'Desligado')}
                        <Toggle on={cfg.enabled} disabled={!!busy || !anyChannel} label={t('central.notify.title', 'Avisos no celular')} onChange={v => save('enabled', { enabled: v })} />
                    </label>
                </div>
                {!anyChannel && <div className="text-xs text-gray-500">{t('central.notify.no_channel', 'Configure o Telegram ou o ntfy abaixo para ligar os avisos.')}</div>}
                {error && <div className="text-sm text-red-500 whitespace-pre-line">{error}</div>}
                {notice && <div className="text-sm text-green-600 dark:text-green-400">{notice}</div>}
            </section>

            <div className="grid gap-6 md:grid-cols-2">
                {/* Telegram */}
                <section className={card}>
                    <div className="flex items-center justify-between">
                        <div>
                            <div className="font-semibold text-gray-900 dark:text-white">Telegram</div>
                            <div className="text-xs text-gray-500">{t('central.notify.tg_desc', 'Um bot seu manda as mensagens. Grátis.')}</div>
                        </div>
                        {cfg.telegram && (
                            <Toggle on={cfg.telegram.enabled} disabled={!!busy} label="Telegram" onChange={v => save('tg-enabled', { telegram: { enabled: v } })} />
                        )}
                    </div>
                    {cfg.env_override.telegram && <div className="text-xs text-gray-500">{t('central.notify.env', 'Definido por variável de ambiente; ela tem prioridade sobre esta tela.')}</div>}
                    {cfg.telegram && (
                        <div className="flex items-center gap-1 text-xs text-gray-600 dark:text-gray-400">
                            <CheckCircle2 size={12} className="text-green-500" />
                            {t('central.notify.tg_saved', 'Bot salvo (token {{hint}}), conversa {{chat}}', { hint: cfg.telegram.token_hint ?? '?', chat: cfg.telegram.chat_id || '—' })}
                        </div>
                    )}
                    <div className="space-y-2">
                        <input type="password" autoComplete="off" value={tgToken} onChange={e => setTgToken(e.target.value)} placeholder={cfg.telegram ? t('central.notify.tg_token_keep', 'Novo token (vazio = manter o atual)') : '123456789:AA…'} className="input input-sm input-bordered w-full font-mono" />
                        <div className="flex gap-2">
                            <input value={tgChat} onChange={e => setTgChat(e.target.value)} placeholder={t('central.notify.chat_id', 'Chat id')} className="input input-sm input-bordered flex-1 font-mono" />
                            <button onClick={findChats} disabled={!!busy || (!tgToken.trim() && !cfg.telegram)} className="btn btn-sm" title={t('central.notify.find_chat_hint', 'Mande /start para o bot no celular e clique aqui')}>
                                {busy === 'chats' ? <Loader2 size={14} className="animate-spin" /> : <RefreshCw size={14} />} {t('central.notify.find_chat', 'Descobrir')}
                            </button>
                        </div>
                        {chats && (
                            chats.length === 0 ? (
                                <div className="text-xs text-gray-500">{t('central.notify.no_chats', 'Nenhuma conversa ainda. Mande /start para o bot no celular e tente de novo.')}</div>
                            ) : (
                                <div className="flex flex-wrap gap-1.5">
                                    {chats.map(c => (
                                        <button key={c.id} onClick={() => setTgChat(c.id)} className={`badge badge-outline gap-1 ${tgChat === c.id ? 'badge-primary' : ''}`}>
                                            {c.name || c.username || c.id} <span className="font-mono opacity-70">{c.id}</span>
                                        </button>
                                    ))}
                                </div>
                            )
                        )}
                        <div className="flex gap-2">
                            <button
                                onClick={() => save('tg-save', { telegram: { ...(tgToken.trim() ? { bot_token: tgToken.trim() } : {}), chat_id: tgChat.trim() } }, () => { setTgToken(''); setChats(null); })}
                                disabled={!!busy || (!cfg.telegram && !tgToken.trim()) || !tgChat.trim()}
                                className="btn btn-sm btn-primary flex-1"
                            >
                                {busy === 'tg-save' && <Loader2 size={14} className="animate-spin" />} {t('common.save', 'Salvar')}
                            </button>
                            <button onClick={() => sendTest('telegram')} disabled={!!busy || !cfg.telegram} className="btn btn-sm">
                                {busy === 'test-telegram' ? <Loader2 size={14} className="animate-spin" /> : <Send size={14} />} {t('central.notify.send_test', 'Enviar teste')}
                            </button>
                            {cfg.telegram && (
                                <button onClick={() => save('tg-remove', { telegram: { remove: true } })} disabled={!!busy} className="btn btn-sm btn-ghost" aria-label={t('central.notify.remove', 'Remover')}>
                                    <Trash2 size={14} />
                                </button>
                            )}
                        </div>
                    </div>
                    <Steps title={t('central.notify.tg_steps', 'Como criar o bot (2 minutos)')}>
                        <li>{t('central.notify.tg_step1', 'No Telegram do celular, abra o @BotFather e mande /newbot.')}{' '}<button className="link link-primary" onClick={() => openExternal('https://t.me/BotFather')}>{t('central.notify.open_botfather', 'Abrir @BotFather')}</button></li>
                        <li>{t('central.notify.tg_step2', 'Escolha um nome e um usuário terminado em "bot". Ele responde com o token: cole no campo acima.')}</li>
                        <li>{t('central.notify.tg_step3', 'Abra a conversa com o seu bot e mande /start.')}</li>
                        <li>{t('central.notify.tg_step4', 'Clique em "Descobrir" para preencher o chat id, depois em Salvar e Enviar teste.')}</li>
                    </Steps>
                </section>

                {/* ntfy */}
                <section className={card}>
                    <div className="flex items-center justify-between">
                        <div>
                            <div className="font-semibold text-gray-900 dark:text-white">ntfy</div>
                            <div className="text-xs text-gray-500">{t('central.notify.ntfy_desc', 'App de notificações sem cadastro. Grátis.')}</div>
                        </div>
                        {cfg.ntfy && (
                            <Toggle on={cfg.ntfy.enabled} disabled={!!busy} label="ntfy" onChange={v => save('nt-enabled', { ntfy: { enabled: v } })} />
                        )}
                    </div>
                    {cfg.env_override.ntfy && <div className="text-xs text-gray-500">{t('central.notify.env', 'Definido por variável de ambiente; ela tem prioridade sobre esta tela.')}</div>}
                    {cfg.ntfy && (
                        <div className="flex items-center gap-1 text-xs text-gray-600 dark:text-gray-400">
                            <CheckCircle2 size={12} className="text-green-500" />
                            {t('central.notify.ntfy_saved', 'Tópico {{hint}} em {{server}}', { hint: cfg.ntfy.topic_hint ?? '?', server: cfg.ntfy.server })}
                        </div>
                    )}
                    <div className="space-y-2">
                        <input value={ntServer} onChange={e => setNtServer(e.target.value)} placeholder="https://ntfy.sh" className="input input-sm input-bordered w-full font-mono" />
                        <div className="flex gap-2">
                            <input type="password" autoComplete="off" value={ntTopic} onChange={e => setNtTopic(e.target.value)} placeholder={cfg.ntfy ? t('central.notify.topic_keep', 'Novo tópico (vazio = manter)') : t('central.notify.topic', 'Nome do tópico')} className="input input-sm input-bordered flex-1 font-mono" />
                            <button onClick={() => setNtTopic(randomTopic())} className="btn btn-sm">{t('central.notify.generate', 'Gerar')}</button>
                        </div>
                        {ntTopic && <div className="text-xs text-gray-500">{t('central.notify.topic_copy', 'Assine este tópico no app ntfy:')} <span className="font-mono text-gray-800 dark:text-gray-200 select-all">{ntTopic}</span></div>}
                        <input type="password" autoComplete="off" value={ntToken} onChange={e => setNtToken(e.target.value)} placeholder={cfg.ntfy?.has_access_token ? t('central.notify.access_keep', 'Token de acesso salvo (vazio = manter)') : t('central.notify.access', 'Token de acesso (opcional)')} className="input input-sm input-bordered w-full font-mono" />
                        <div className="flex gap-2">
                            <button
                                onClick={() => save('nt-save', { ntfy: { server: ntServer.trim(), ...(ntTopic.trim() ? { topic: ntTopic.trim() } : {}), ...(ntToken.trim() ? { access_token: ntToken.trim() } : {}) } }, () => { setNtTopic(''); setNtToken(''); })}
                                disabled={!!busy || (!cfg.ntfy && !ntTopic.trim())}
                                className="btn btn-sm btn-primary flex-1"
                            >
                                {busy === 'nt-save' && <Loader2 size={14} className="animate-spin" />} {t('common.save', 'Salvar')}
                            </button>
                            <button onClick={() => sendTest('ntfy')} disabled={!!busy || !cfg.ntfy} className="btn btn-sm">
                                {busy === 'test-ntfy' ? <Loader2 size={14} className="animate-spin" /> : <Send size={14} />} {t('central.notify.send_test', 'Enviar teste')}
                            </button>
                            {cfg.ntfy && (
                                <button onClick={() => save('nt-remove', { ntfy: { remove: true } })} disabled={!!busy} className="btn btn-sm btn-ghost" aria-label={t('central.notify.remove', 'Remover')}>
                                    <Trash2 size={14} />
                                </button>
                            )}
                        </div>
                    </div>
                    <Steps title={t('central.notify.ntfy_steps', 'Como usar o ntfy')}>
                        <li>{t('central.notify.ntfy_step1', 'Instale o app ntfy no celular (Play Store, F-Droid ou App Store).')}{' '}<button className="link link-primary" onClick={() => openExternal('https://ntfy.sh/app')}>ntfy.sh/app</button></li>
                        <li>{t('central.notify.ntfy_step2', 'Clique em "Gerar" para criar um tópico difícil de adivinhar: quem souber o nome lê as mensagens.')}</li>
                        <li>{t('central.notify.ntfy_step3', 'No app, toque em + e assine o mesmo tópico. Depois Salvar e Enviar teste.')}</li>
                    </Steps>
                </section>
            </div>

            <section className={card}>
                <div>
                    <div className="font-semibold text-gray-900 dark:text-white">{t('central.notify.events', 'Quando avisar')}</div>
                    <div className="text-xs text-gray-500">
                        {cfg.env_override.events
                            ? t('central.notify.events_env', 'A lista vem da variável ABV_NOTIFY_EVENTS.')
                            : t('central.notify.events_desc', 'Vale para as tarefas da Central, da Orquestração, de Comparar agentes e de Equipes.')}
                    </div>
                </div>
                <div className="grid gap-2 md:grid-cols-2">
                    {cfg.events.map(ev => (
                        <label key={ev.key} className="flex items-start gap-3 rounded-lg border border-gray-200 dark:border-base-300 px-3 py-2 cursor-pointer">
                            <input type="checkbox" className="checkbox checkbox-sm checkbox-primary mt-0.5" checked={ev.enabled} disabled={!!busy} onChange={e => save(`ev-${ev.key}`, { events: { [ev.key]: e.target.checked } })} />
                            <span>
                                <span className="block text-sm text-gray-900 dark:text-gray-100">{t(`central.notify.ev.${ev.key}`, ev.title)}</span>
                                <span className="block text-xs text-gray-500">{t(`central.notify.ev.${ev.key}_desc`, '')}</span>
                            </span>
                        </label>
                    ))}
                </div>
            </section>

            <section className={card}>
                <div className="flex items-center justify-between">
                    <div className="font-semibold text-gray-900 dark:text-white flex items-center gap-2"><BellRing size={16} /> {t('central.notify.history', 'Últimos envios')}</div>
                    <button onClick={() => sendTest()} disabled={!!busy || !anyChannel} className="btn btn-sm btn-ghost">
                        {busy === 'test-all' ? <Loader2 size={14} className="animate-spin" /> : <Send size={14} />} {t('central.notify.test_all', 'Testar todos')}
                    </button>
                </div>
                {cfg.history.length === 0 ? (
                    <div className="text-xs text-gray-500">{t('central.notify.history_empty', 'Nada enviado ainda.')}</div>
                ) : (
                    <ul className="divide-y divide-gray-200 dark:divide-base-300 text-sm">
                        {cfg.history.map((h, i) => (
                            <li key={i} className="py-2 flex items-start gap-2">
                                {h.ok ? <CheckCircle2 size={14} className="text-green-500 mt-0.5 shrink-0" /> : <XCircle size={14} className="text-red-500 mt-0.5 shrink-0" />}
                                <div className="min-w-0 flex-1">
                                    <div className="text-gray-900 dark:text-gray-100">
                                        {t(`central.notify.ev.${h.kind}`, h.title)}
                                        {h.project && <span className="text-gray-500"> · {h.project}</span>}
                                    </div>
                                    {h.error && <div className="text-xs text-red-500 break-words">{h.error}</div>}
                                </div>
                                <span className="text-xs text-gray-500 shrink-0">{CHANNEL_LABEL[h.channel] ?? h.channel} · {timeAgo(h.at)}</span>
                            </li>
                        ))}
                    </ul>
                )}
                <div className="text-xs text-gray-500 border-t border-gray-200 dark:border-base-300 pt-3">
                    {t('central.notify.whatsapp', 'WhatsApp: a API oficial exige conta WhatsApp Business verificada na Meta e cobra por conversa, por isso não está aqui. O passo a passo está em docs/AVISOS_CELULAR.md.')}
                </div>
            </section>
        </div>
    );
}
