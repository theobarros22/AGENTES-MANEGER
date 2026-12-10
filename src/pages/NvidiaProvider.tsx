import { type FormEvent, useEffect, useState } from 'react';
import { Channel, invoke } from '@tauri-apps/api/core';
import { Link } from 'react-router-dom';
import { isTauri } from '../utils/env';

type Credential = { id: string; label: string; status: string; retry_at: number };
type Result = { model: string; label: string; switches: number };
type Chunk = { kind: 'answer' | 'reasoning'; text: string };
const call = <T,>(action: string, fields = {}) =>
    invoke<T>('native_agents_command', { payload: { action, ...fields } });
const statusText: Record<string, string> = {
    available: 'Conectada', untested: 'Não testada', denied: 'Acesso recusado',
    limited: 'Limite atingido', error: 'Falha na solicitação',
};
const input = 'input input-bordered w-full';

export default function NvidiaProvider() {
    const [credentials, setCredentials] = useState<Credential[]>([]);
    const [models, setModels] = useState<string[]>([]);
    const [model, setModel] = useState('');
    const [output, setOutput] = useState<Result>();
    const [showReasoning, setShowReasoning] = useState(false);
    const [answer, setAnswer] = useState('');
    const [reasoning, setReasoning] = useState('');
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState('');
    const [notice, setNotice] = useState('');
    const desktop = isTauri() && navigator.userAgent.includes('Windows');

    useEffect(() => {
        let active = true;
        if (desktop) {
            call<Credential[]>('nvidia_list')
                .then(rows => { if (active) setCredentials(rows); })
                .catch(err => { if (active) setError(String(err)); });
        }
        return () => { active = false; };
    }, [desktop]);

    const perform = async (operation: () => Promise<void>) => {
        setBusy(true);
        setError('');
        setNotice('');
        try {
            await operation();
        } catch (err) {
            setError(String(err));
        } finally {
            try {
                setCredentials(await call<Credential[]>('nvidia_list'));
            } catch {
                setError(previous => previous || 'Não foi possível atualizar o estado das chaves.');
            }
            setBusy(false);
        }
    };

    const save = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        const form = event.currentTarget;
        const fields = new FormData(form);
        void perform(async () => {
            await call('nvidia_add', { label: fields.get('label'), key: fields.get('key') });
            form.reset();
            setNotice('Chave salva com proteção do Windows.');
        });
    };

    const run = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        const prompt = new FormData(event.currentTarget).get('prompt');
        setOutput(undefined);
        setAnswer('');
        setReasoning('');
        void perform(async () => {
            const onChunk = new Channel<Chunk>();
            onChunk.onmessage = ({ kind, text }) => {
                if (kind === 'answer') setAnswer(previous => previous + text);
                if (kind === 'reasoning') setReasoning(previous => previous + text);
            };
            setOutput(await invoke<Result>('native_agents_stream', {
                payload: { action: 'nvidia_run', model, prompt, show_reasoning: showReasoning },
                onChunk,
            }));
        });
    };

    return (
        <main className="mx-auto max-w-5xl space-y-5 p-5">
            <Link to="/native-agents" className="link text-sm">Voltar para Agentes</Link>
            <h1 className="text-2xl font-bold">Provedores de API — NVIDIA</h1>
            {!desktop ? <p>O cadastro de chaves NVIDIA está disponível no aplicativo do Windows.</p> : (
                <>
                    {error && <p role="alert" className="text-error">{error}</p>}
                    <p role="status">{busy ? 'Aguardando resposta…' : notice}</p>
                    <section className="space-y-4 rounded-2xl border border-base-content/10 p-4">
                        <h2 id="nvidia-credentials-heading" className="font-semibold">Chaves NVIDIA</h2>
                        <form method="post" aria-labelledby="nvidia-credentials-heading" onSubmit={save}>
                            <fieldset disabled={busy} className="grid items-end gap-3 sm:grid-cols-[1fr_1fr_auto]">
                                <legend className="sr-only">Cadastrar chave</legend>
                                <label className="grid gap-1 text-sm">Nome da chave<input className={input} name="label" maxLength={80} required /></label>
                                <label className="grid gap-1 text-sm">Chave de API<input className={input} type="password" name="key" maxLength={512} autoComplete="off" spellCheck={false} required /></label>
                                <button className="btn btn-primary" type="submit">Cadastrar</button>
                            </fieldset>
                        </form>
                        {credentials.length === 0 && <p className="text-sm">Nenhuma chave cadastrada.</p>}
                        <ul className="divide-y divide-base-content/10">
                            {credentials.map(credential => (
                                <li key={credential.id} className="flex flex-wrap items-center justify-between gap-2 py-3">
                                    <div className="min-w-0 break-words">
                                        <p className="font-medium">{credential.label}</p>
                                        <p className="text-sm">{credential.status === 'limited' && credential.retry_at <= Date.now() / 1000
                                            ? 'Pode tentar novamente' : statusText[credential.status] || 'Não testada'}</p>
                                    </div>
                                    <div className="flex flex-wrap gap-2">
                                        <button type="button" disabled={busy} className="btn btn-sm" onClick={() => void perform(async () => {
                                            const result = await call<{ status: string; models: string[] }>('nvidia_test', { id: credential.id });
                                            setModels(previous => Array.from(new Set([...previous, ...result.models])).sort());
                                            setNotice(`${credential.label}: ${statusText[result.status]}`);
                                        })}>Testar conexão</button>
                                        <button type="button" disabled={busy} className="btn btn-sm" onClick={() => {
                                            if (window.confirm(`Remover a chave “${credential.label}” deste computador?`)) {
                                                void perform(async () => { await call('nvidia_remove', { id: credential.id }); });
                                            }
                                        }}>Remover</button>
                                    </div>
                                </li>
                            ))}
                        </ul>
                    </section>
                    <section className="space-y-4 rounded-2xl border border-base-content/10 p-4">
                        <h2 id="nvidia-run-heading" className="font-semibold">Executar com NVIDIA</h2>
                        <p className="text-sm">Ao receber um limite da NVIDIA, o gerenciador tenta a próxima chave disponível com o mesmo modelo.</p>
                        <form method="post" aria-labelledby="nvidia-run-heading" onSubmit={run}>
                            <fieldset disabled={busy || credentials.length === 0} className="space-y-3">
                                <legend className="sr-only">Configuração da tarefa</legend>
                                <label className="grid gap-1 text-sm">Modelo NVIDIA<input className={input} name="model" value={model} onChange={event => setModel(event.target.value)} list="nvidia-models" maxLength={160} spellCheck={false} required /></label>
                                <datalist id="nvidia-models">{models.map(id => <option key={id} value={id} />)}</datalist>
                                <label className="grid gap-1 text-sm">Tarefa<textarea className="textarea textarea-bordered w-full" name="prompt" maxLength={20000} rows={4} required /></label>
                                <label className="flex items-center gap-2 text-sm">
                                    <input type="checkbox" className="checkbox checkbox-sm" checked={showReasoning}
                                        onChange={event => setShowReasoning(event.target.checked)} />
                                    Mostrar raciocínio quando o modelo disponibilizar
                                </label>
                                <button type="submit" className="btn btn-primary">Executar com troca automática</button>
                            </fieldset>
                        </form>
                        {output && <p className="text-sm">{output.model} · {output.label} · {output.switches} troca(s)</p>}
                        {showReasoning && reasoning && <details open>
                            <summary>Raciocínio disponibilizado pela NVIDIA</summary>
                            <pre className="max-h-72 overflow-auto whitespace-pre-wrap break-words rounded-xl bg-base-200 p-3 text-sm">{reasoning}</pre>
                        </details>}
                        {answer && <section aria-label="Resposta">
                            <h3 className="font-medium">Resposta</h3>
                            <pre className="max-h-96 overflow-auto whitespace-pre-wrap break-words rounded-xl bg-base-200 p-3 text-sm">{answer}</pre>
                        </section>}
                    </section>
                </>
            )}
        </main>
    );
}
