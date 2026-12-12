import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useNavigate } from 'react-router-dom';
import { Bot, CheckCircle2, Copy, ExternalLink, Github, KeyRound, Loader2, LogOut, Network, Terminal, Users } from 'lucide-react';
import { copyToClipboard } from '../../utils/clipboard';
import { central, errorText, GithubView, openExternal } from './api';
import { CENTRAL_TOOLS, isToolAvailable } from './modules';

interface Props {
    github: GithubView;
    onChanged: () => void;
}

interface DeviceStart {
    user_code: string;
    verification_uri: string;
    interval: number;
    expires_in: number;
}

const SOURCE_LABEL: Record<string, string> = {
    device_flow: 'login pelo navegador',
    gh_cli: 'gh CLI',
    token: 'token pessoal',
};

export default function ConnectionsPanel({ github, onChanged }: Props) {
    const { t } = useTranslation();
    const navigate = useNavigate();
    const [clientId, setClientId] = useState(github.client_id ?? '');
    const [token, setToken] = useState('');
    const [device, setDevice] = useState<DeviceStart | null>(null);
    const [busy, setBusy] = useState<string | null>(null);
    const [error, setError] = useState<string | null>(null);
    const timer = useRef<number | null>(null);

    useEffect(() => () => { if (timer.current) window.clearTimeout(timer.current); }, []);
    useEffect(() => { if (github.client_id && !clientId) setClientId(github.client_id); }, [github.client_id]); // eslint-disable-line react-hooks/exhaustive-deps

    const run = async (key: string, fn: () => Promise<void>) => {
        setBusy(key);
        setError(null);
        try {
            await fn();
        } catch (e) {
            setError(errorText(e));
        } finally {
            setBusy(null);
        }
    };

    const poll = (interval: number) => {
        timer.current = window.setTimeout(async () => {
            try {
                const r = await central<{ status: string; error?: string }>('github_device_poll');
                if (r.status === 'pending') return poll(interval);
                setDevice(null);
                if (r.status === 'failed') setError(r.error ?? 'Falhou.');
                onChanged();
            } catch (e) {
                setDevice(null);
                setError(errorText(e));
            }
        }, interval * 1000);
    };

    const startDevice = () => run('device', async () => {
        const d = await central<DeviceStart>('github_device_start', { client_id: clientId });
        setDevice(d);
        await copyToClipboard(d.user_code).catch(() => undefined);
        await openExternal(d.verification_uri);
        poll(d.interval);
    });

    const cancelDevice = async () => {
        if (timer.current) window.clearTimeout(timer.current);
        setDevice(null);
        await central('github_device_cancel').catch(() => undefined);
    };

    const services = [
        { tool: 'accounts', icon: Users, title: t('central.conn.google', 'Contas Google / Antigravity'), desc: t('central.conn.google_desc', 'As contas que alimentam o gateway e os modelos das conversas.') },
        { tool: 'agents', icon: Bot, title: t('central.conn.agents', 'Claude Code e Codex'), desc: t('central.conn.agents_desc', 'Uma assinatura ativa por serviço, usada pelos agentes nativos.') },
        { tool: 'proxy', icon: Network, title: t('central.conn.proxy', 'Chave do gateway local'), desc: t('central.conn.proxy_desc', 'Chave usada por apps e ferramentas que chamam o gateway.') },
    ];

    return (
        <div className="p-6 space-y-6 max-w-4xl">
            <section className="rounded-xl border border-gray-200 dark:border-base-300 bg-white dark:bg-base-100 p-5 space-y-4">
                <div className="flex items-center gap-3">
                    <Github size={22} />
                    <div className="flex-1">
                        <div className="font-semibold text-gray-900 dark:text-white">GitHub</div>
                        <div className="text-xs text-gray-500">{t('central.conn.github_desc', 'Para listar e clonar repositórios. O token fica cifrado no seu computador.')}</div>
                    </div>
                    {github.connected && (
                        <button onClick={() => run('logout', async () => { await central('github_logout'); onChanged(); })} className="btn btn-sm btn-ghost">
                            <LogOut size={14} /> {t('central.conn.logout', 'Desconectar')}
                        </button>
                    )}
                </div>

                {github.connected ? (
                    <div className="flex items-center gap-3 text-sm">
                        {github.avatar_url && <img src={github.avatar_url} alt="" className="h-9 w-9 rounded-full" />}
                        <div>
                            <div className="flex items-center gap-1 text-gray-900 dark:text-white font-medium">
                                <CheckCircle2 size={14} className="text-green-500" /> {github.name || github.login} <span className="text-gray-500 font-normal">@{github.login}</span>
                            </div>
                            <div className="text-xs text-gray-500">
                                {SOURCE_LABEL[github.source ?? ''] ?? github.source}
                                {github.scopes.length > 0 && ` · ${t('central.conn.scopes', 'escopos')}: ${github.scopes.join(', ')}`}
                            </div>
                        </div>
                    </div>
                ) : (
                    <div className="grid gap-4 md:grid-cols-3">
                        <div className="space-y-2">
                            <div className="text-sm font-medium text-gray-900 dark:text-gray-100">{t('central.conn.device', 'Login pelo navegador')}</div>
                            <p className="text-xs text-gray-500">
                                {t('central.conn.device_hint', 'Crie um OAuth App seu no GitHub, ative "Device Flow" e cole o Client ID.')}{' '}
                                <button className="link link-primary" onClick={() => openExternal('https://github.com/settings/applications/new')}>{t('central.conn.create_app', 'Criar OAuth App')}</button>
                            </p>
                            <input value={clientId} onChange={e => setClientId(e.target.value)} placeholder="Client ID" className="input input-sm input-bordered w-full font-mono" />
                            {device ? (
                                <div className="rounded-lg bg-gray-100 dark:bg-base-200 p-3 space-y-2 text-xs">
                                    <div>{t('central.conn.device_code', 'Digite este código no GitHub (já foi copiado):')}</div>
                                    <div className="flex items-center gap-2">
                                        <span className="font-mono text-lg tracking-widest text-gray-900 dark:text-white">{device.user_code}</span>
                                        <button onClick={() => copyToClipboard(device.user_code)} className="p-1"><Copy size={12} /></button>
                                    </div>
                                    <button className="link link-primary inline-flex items-center gap-1" onClick={() => openExternal(device.verification_uri)}>
                                        {device.verification_uri} <ExternalLink size={10} />
                                    </button>
                                    <div className="flex items-center gap-2 text-gray-500"><Loader2 size={12} className="animate-spin" /> {t('central.conn.waiting', 'Esperando você autorizar…')}</div>
                                    <button onClick={cancelDevice} className="btn btn-xs btn-ghost">{t('common.cancel', 'Cancelar')}</button>
                                </div>
                            ) : (
                                <button onClick={startDevice} disabled={!clientId.trim() || !!busy} className="btn btn-sm btn-primary w-full">
                                    {busy === 'device' && <Loader2 size={14} className="animate-spin" />} {t('central.conn.device_btn', 'Entrar com GitHub')}
                                </button>
                            )}
                        </div>
                        <div className="space-y-2">
                            <div className="text-sm font-medium text-gray-900 dark:text-gray-100 flex items-center gap-1"><Terminal size={14} /> gh CLI</div>
                            <p className="text-xs text-gray-500">{t('central.conn.gh_hint', 'Se você já rodou "gh auth login" neste computador, reaproveite esse login.')}</p>
                            <button onClick={() => run('gh', async () => { await central('github_import_gh'); onChanged(); })} disabled={!!busy} className="btn btn-sm w-full">
                                {busy === 'gh' && <Loader2 size={14} className="animate-spin" />} {t('central.conn.gh_btn', 'Usar login do gh')}
                            </button>
                        </div>
                        <div className="space-y-2">
                            <div className="text-sm font-medium text-gray-900 dark:text-gray-100 flex items-center gap-1"><KeyRound size={14} /> {t('central.conn.token', 'Token pessoal')}</div>
                            <p className="text-xs text-gray-500">
                                {t('central.conn.token_hint', 'Cole um token fine-grained com acesso aos repositórios que quiser.')}{' '}
                                <button className="link link-primary" onClick={() => openExternal('https://github.com/settings/personal-access-tokens/new')}>{t('central.conn.create_token', 'Criar token')}</button>
                            </p>
                            <input type="password" value={token} onChange={e => setToken(e.target.value)} placeholder="github_pat_…" className="input input-sm input-bordered w-full font-mono" autoComplete="off" />
                            <button onClick={() => run('token', async () => { await central('github_save_token', { token }); setToken(''); onChanged(); })} disabled={!token.trim() || !!busy} className="btn btn-sm w-full">
                                {busy === 'token' && <Loader2 size={14} className="animate-spin" />} {t('central.conn.token_btn', 'Salvar token')}
                            </button>
                        </div>
                    </div>
                )}
                {error && <div className="text-sm text-red-500">{error}</div>}
            </section>

            <section className="space-y-3">
                <h2 className="text-sm font-semibold uppercase tracking-wide text-gray-500">{t('central.conn.others', 'Outros serviços')}</h2>
                <div className="grid gap-3 md:grid-cols-3">
                    {services.map(s => {
                        const tool = CENTRAL_TOOLS.find(x => x.id === s.tool)!;
                        const available = isToolAvailable(tool);
                        return (
                            <button
                                key={s.tool}
                                disabled={!available}
                                onClick={() => navigate(tool.route)}
                                className="text-left rounded-xl border border-gray-200 dark:border-base-300 p-4 hover:border-blue-500 disabled:opacity-50 disabled:hover:border-gray-200 bg-white dark:bg-base-100"
                            >
                                <s.icon size={18} className="text-blue-500 mb-2" />
                                <div className="text-sm font-medium text-gray-900 dark:text-white">{s.title}</div>
                                <div className="text-xs text-gray-500 mt-1">{s.desc}</div>
                                {!available && tool.pr && <div className="text-[11px] text-gray-500 mt-2">{t('central.tools.after_pr', 'Disponível quando a PR #{{pr}} for mesclada', { pr: tool.pr })}</div>}
                            </button>
                        );
                    })}
                </div>
            </section>
        </div>
    );
}
