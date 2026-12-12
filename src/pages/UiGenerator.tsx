import { useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Copy, Download, Loader2, Plus, Trash2 } from 'lucide-react';
import { useProxyModels } from '../hooks/useProxyModels';
import { request as invoke } from '../utils/request';
import { isTauri } from '../utils/env';
import { copyToClipboard } from '../utils/clipboard';
import { showToast } from '../components/common/ToastContainer';
import {
    UiVersion,
    loadUiVersions,
    saveUiVersions,
    pickDefaultModel,
    makeVersionTitle,
} from './uiGeneratorStore';

interface UiGenerateResponse {
    html: string;
    model: string;
    notes?: string | null;
    reference_chars?: number | null;
}

type View = 'preview' | 'code';

/**
 * Gerador de UI, inspirado no open-lovable (firecrawl/open-lovable, MIT).
 * Gera uma página HTML autocontida pelo gateway local e mostra a prévia num iframe isolado.
 */
export default function UiGenerator() {
    const { t } = useTranslation();
    const { models } = useProxyModels();

    const [versions, setVersions] = useState<UiVersion[]>(() => loadUiVersions());
    const [activeId, setActiveId] = useState<string | null>(() => loadUiVersions()[0]?.id ?? null);
    const [prompt, setPrompt] = useState('');
    const [referenceUrl, setReferenceUrl] = useState('');
    const [model, setModel] = useState('');
    const [view, setView] = useState<View>('preview');
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);

    const active = useMemo(() => versions.find(v => v.id === activeId) ?? null, [versions, activeId]);

    useEffect(() => {
        if (!model && models.length > 0) {
            setModel(pickDefaultModel(models.map(m => m.id)));
        }
    }, [models, model]);

    useEffect(() => {
        saveUiVersions(versions);
    }, [versions]);

    const generate = async (refine: boolean) => {
        if (!prompt.trim() || !model || busy) return;
        setBusy(true);
        setError(null);
        try {
            const result = await invoke<UiGenerateResponse>('ui_generator_generate', {
                request: {
                    prompt: prompt.trim(),
                    model,
                    current_html: refine && active ? active.html : null,
                    reference_url: referenceUrl.trim() || null,
                },
            });
            const version: UiVersion = {
                id: `${Date.now()}`,
                title: makeVersionTitle(prompt),
                prompt: prompt.trim(),
                model: result.model,
                html: result.html,
                notes: result.notes ?? undefined,
                parentId: refine && active ? active.id : undefined,
                createdAt: Date.now(),
            };
            setVersions(prev => [version, ...prev]);
            setActiveId(version.id);
            setPrompt('');
            setView('preview');
        } catch (e) {
            setError(String(e));
        } finally {
            setBusy(false);
        }
    };

    const removeVersion = (id: string) => {
        setVersions(prev => prev.filter(v => v.id !== id));
        if (activeId === id) setActiveId(null);
    };

    const copyHtml = async () => {
        if (!active) return;
        const ok = await copyToClipboard(active.html);
        showToast(ok ? t('ui_generator.copied', 'HTML copiado') : t('common.error'), ok ? 'success' : 'error');
    };

    const downloadHtml = async () => {
        if (!active) return;
        const fileName = `pagina-${active.id}.html`;
        try {
            if (isTauri()) {
                const { save } = await import('@tauri-apps/plugin-dialog');
                const path = await save({ filters: [{ name: 'HTML', extensions: ['html'] }], defaultPath: fileName });
                if (!path) return;
                await invoke('save_text_file', { path, content: active.html });
                showToast(`${t('common.success')} ${path}`, 'success');
            } else {
                const url = URL.createObjectURL(new Blob([active.html], { type: 'text/html' }));
                const a = document.createElement('a');
                a.href = url;
                a.download = fileName;
                document.body.appendChild(a);
                a.click();
                document.body.removeChild(a);
                URL.revokeObjectURL(url);
            }
        } catch (e) {
            showToast(`${t('common.error')}: ${e}`, 'error');
        }
    };

    const canRun = !!prompt.trim() && !!model && !busy;
    const inputClass =
        'w-full rounded-lg border border-gray-900/[0.08] dark:border-white/[0.08] bg-gray-50 dark:bg-gray-800 px-3 text-sm text-gray-900 dark:text-gray-50 placeholder:text-gray-500 focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-500';
    const secondaryButton =
        'h-9 inline-flex items-center gap-2 rounded-lg border border-gray-900/[0.08] dark:border-white/[0.08] bg-gray-50 dark:bg-gray-800 px-3 text-sm text-gray-900 dark:text-gray-50 transition-colors duration-150 hover:bg-gray-100 dark:hover:bg-gray-700 disabled:opacity-50';

    return (
        <div className="h-full flex flex-col gap-6 p-6 max-w-[1600px] mx-auto w-full">
            <header className="flex flex-col gap-1">
                <h1 className="text-[28px] font-medium text-gray-900 dark:text-gray-50">
                    {t('ui_generator.title', 'Gerador de UI')}
                </h1>
                <p className="text-sm text-gray-600 dark:text-gray-400">
                    {t(
                        'ui_generator.subtitle',
                        'Descreva uma página ou informe um site de referência. O gateway gera um HTML único, sem servidores externos.',
                    )}
                </p>
            </header>

            <div className="flex-1 min-h-0 grid grid-cols-1 lg:grid-cols-[360px_1fr] gap-4">
                <aside className="flex flex-col gap-4 min-h-0">
                    <section className="rounded-2xl border border-gray-900/[0.08] dark:border-white/[0.08] bg-white dark:bg-gray-900 p-4 flex flex-col gap-3">
                        <label className="flex flex-col gap-1 text-xs text-gray-600 dark:text-gray-400">
                            {t('ui_generator.model', 'Modelo')}
                            <select className={`${inputClass} h-9`} value={model} onChange={e => setModel(e.target.value)}>
                                {models.length === 0 && <option value="">{t('ui_generator.no_models', 'Nenhum modelo disponível')}</option>}
                                {models.map(m => (
                                    <option key={m.id} value={m.id}>{m.name || m.id}</option>
                                ))}
                            </select>
                        </label>
                        <label className="flex flex-col gap-1 text-xs text-gray-600 dark:text-gray-400">
                            {active ? t('ui_generator.change_request', 'O que mudar') : t('ui_generator.prompt', 'O que gerar')}
                            <textarea
                                className={`${inputClass} py-2 min-h-[120px] resize-y`}
                                value={prompt}
                                onChange={e => setPrompt(e.target.value)}
                                onKeyDown={e => {
                                    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') generate(!!active);
                                }}
                                placeholder={
                                    active
                                        ? t('ui_generator.change_placeholder', 'Ex.: troque o hero por um carrossel e deixe os botões arredondados')
                                        : t('ui_generator.prompt_placeholder', 'Ex.: landing page de uma barbearia com preços, depoimentos e botão de agendar')
                                }
                            />
                        </label>
                        <label className="flex flex-col gap-1 text-xs text-gray-600 dark:text-gray-400">
                            {t('ui_generator.reference', 'Site de referência (opcional)')}
                            <input
                                className={`${inputClass} h-9 font-mono`}
                                value={referenceUrl}
                                onChange={e => setReferenceUrl(e.target.value)}
                                placeholder="https://"
                                inputMode="url"
                            />
                        </label>
                        <div className="flex gap-2">
                            <button
                                type="button"
                                disabled={!canRun}
                                onClick={() => generate(!!active)}
                                className="h-9 flex-1 inline-flex items-center justify-center gap-2 rounded-lg bg-blue-500 px-3 text-sm font-medium text-white transition-colors duration-150 hover:bg-blue-600 disabled:opacity-50"
                            >
                                {busy && <Loader2 className="w-4 h-4 animate-spin" />}
                                {busy
                                    ? t('ui_generator.generating', 'Gerando…')
                                    : active
                                        ? t('ui_generator.refine', 'Aplicar mudança')
                                        : t('ui_generator.generate', 'Gerar página')}
                            </button>
                            {active && (
                                <button
                                    type="button"
                                    className={secondaryButton}
                                    onClick={() => setActiveId(null)}
                                    title={t('ui_generator.new_page', 'Nova página')}
                                >
                                    <Plus className="w-4 h-4" />
                                </button>
                            )}
                        </div>
                        {error && (
                            <p className="text-xs text-[#e5484d] whitespace-pre-wrap break-words">{error}</p>
                        )}
                    </section>

                    <section className="flex-1 min-h-0 rounded-2xl border border-gray-900/[0.08] dark:border-white/[0.08] bg-white dark:bg-gray-900 p-2 overflow-y-auto">
                        <h2 className="px-2 py-1 text-xs text-gray-500">{t('ui_generator.versions', 'Versões')}</h2>
                        {versions.length === 0 ? (
                            <p className="px-2 py-3 text-sm text-gray-500">{t('ui_generator.empty_versions', 'Nada gerado ainda.')}</p>
                        ) : (
                            <ul className="flex flex-col gap-1">
                                {versions.map(v => (
                                    <li key={v.id}>
                                        <div
                                            className={`group flex items-start gap-2 rounded-lg px-2 py-2 transition-colors duration-150 ${v.id === activeId ? 'bg-gray-100 dark:bg-gray-800' : 'hover:bg-gray-50 dark:hover:bg-gray-800/60'}`}
                                        >
                                            <button type="button" className="flex-1 text-left min-w-0" onClick={() => setActiveId(v.id)}>
                                                <span className="block truncate text-sm text-gray-900 dark:text-gray-50">{v.title}</span>
                                                <span className="block truncate font-mono text-xs text-gray-500 tabular-nums">
                                                    {new Date(v.createdAt).toLocaleString()} · {v.model}
                                                </span>
                                            </button>
                                            <button
                                                type="button"
                                                className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100 text-gray-500 hover:text-[#e5484d] transition-opacity duration-150"
                                                onClick={() => removeVersion(v.id)}
                                                title={t('common.delete')}
                                            >
                                                <Trash2 className="w-4 h-4" />
                                            </button>
                                        </div>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </section>
                </aside>

                <section className="min-h-[480px] flex flex-col rounded-2xl border border-gray-900/[0.08] dark:border-white/[0.08] bg-white dark:bg-gray-900 overflow-hidden">
                    <div className="flex items-center justify-between gap-2 border-b border-gray-900/[0.08] dark:border-white/[0.08] p-2">
                        <div className="inline-flex rounded-lg border border-gray-900/[0.08] dark:border-white/[0.08] bg-gray-100/60 dark:bg-gray-900 p-0.5" role="tablist">
                            {(['preview', 'code'] as View[]).map(v => (
                                <button
                                    key={v}
                                    type="button"
                                    role="tab"
                                    aria-selected={view === v}
                                    onClick={() => setView(v)}
                                    className={`h-8 rounded-md px-3 text-sm transition-colors duration-150 ${view === v ? 'bg-white dark:bg-gray-800 text-gray-900 dark:text-gray-50' : 'text-gray-600 dark:text-gray-400'}`}
                                >
                                    {v === 'preview' ? t('ui_generator.preview', 'Prévia') : t('ui_generator.code', 'Código')}
                                </button>
                            ))}
                        </div>
                        <div className="flex gap-2">
                            <button type="button" className={secondaryButton} disabled={!active} onClick={copyHtml}>
                                <Copy className="w-4 h-4" />
                                {t('ui_generator.copy', 'Copiar')}
                            </button>
                            <button type="button" className={secondaryButton} disabled={!active} onClick={downloadHtml}>
                                <Download className="w-4 h-4" />
                                {t('ui_generator.download', 'Baixar .html')}
                            </button>
                        </div>
                    </div>
                    <div className="flex-1 min-h-0">
                        {!active ? (
                            <div className="h-full flex items-center justify-center p-8 text-center text-sm text-gray-500">
                                {t('ui_generator.empty_preview', 'A prévia aparece aqui. Requer o proxy em execução e ao menos uma conta ativa.')}
                            </div>
                        ) : view === 'preview' ? (
                            <iframe
                                key={active.id}
                                title={active.title}
                                srcDoc={active.html}
                                sandbox="allow-scripts allow-forms allow-modals"
                                referrerPolicy="no-referrer"
                                className="w-full h-full bg-white"
                            />
                        ) : (
                            <pre className="h-full overflow-auto p-4 font-mono text-xs text-gray-800 dark:text-gray-200 whitespace-pre-wrap break-words">
                                {active.html}
                            </pre>
                        )}
                    </div>
                    {active?.notes && view === 'preview' && (
                        <p className="border-t border-gray-900/[0.08] dark:border-white/[0.08] px-4 py-2 text-xs text-gray-600 dark:text-gray-400 whitespace-pre-wrap">
                            {active.notes}
                        </p>
                    )}
                </section>
            </div>
        </div>
    );
}
