import { FormEvent, useEffect, useRef, useState } from 'react';
import { Bot, LogIn, Play, RefreshCw, Square, UserPlus } from 'lucide-react';
import { open } from '@tauri-apps/plugin-dialog';
import { useNavigate } from 'react-router-dom';
import { request } from '../utils/request';
import { isTauri } from '../utils/env';

type Provider = 'claude' | 'codex';
type Profile = { id: string; provider: Provider; label: string; enabled: number; depleted: number };
type Job = { id: string; provider: Provider; model: string; status: string; output?: string; profile_id?: string };
type Snapshot = { profiles: Profile[]; jobs: Job[] };
const statusText: Record<string, string> = { queued: 'Na fila', running: 'Em execução', completed: 'Concluída',
  failed: 'Falhou — consulte o resultado', no_accounts: 'Sem contas disponíveis', resume_required: 'Retomada manual necessária',
  timeout: 'Tempo máximo atingido', cancelled: 'Cancelada', busy: 'Outra tarefa está em execução' };
const serviceName = (p: Provider) => p === 'claude' ? 'Claude Code' : 'Codex / ChatGPT';
const call = <T,>(payload: Record<string, unknown>) => request<T>('native_agents_command', { payload });
const field = 'w-full px-3 py-2.5 rounded-xl border border-gray-400 dark:border-gray-600 bg-white dark:bg-base-200 text-base-content focus-visible:outline focus-visible:outline-2 focus-visible:outline-blue-500 focus-visible:outline-offset-2';
const secondary = 'inline-flex items-center justify-center gap-2 px-3 py-2 min-h-10 rounded-xl border border-gray-300 dark:border-gray-600 hover:bg-gray-100 dark:hover:bg-base-200 disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-blue-500 focus-visible:outline-offset-2';

export default function NativeAgents() {
  const navigate = useNavigate();
  const [provider, setProvider] = useState<Provider>('claude');
  const [snapshot, setSnapshot] = useState<Snapshot>({ profiles: [], jobs: [] });
  const [label, setLabel] = useState('');
  const [model, setModel] = useState('sonnet');
  const [cwd, setCwd] = useState('');
  const [prompt, setPrompt] = useState('');
  const [selected, setSelected] = useState('');
  const [job, setJob] = useState<Job | null>(null);
  const [auth, setAuth] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const pending = useRef(false);
  const errorBox = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const before = document.title;
    document.title = 'Agentes — AGENTES MANEGER';
    return () => { document.title = before; };
  }, []);

  useEffect(() => {
    let stopped = false;
    let inFlight = false;
    const refresh = async () => {
      if (inFlight) return;
      inFlight = true;
      try {
        const data = await call<Snapshot>({ action: 'snapshot' });
        if (stopped) return;
        setSnapshot(data);
        if (selected) {
          const current = await call<Job>({ action: 'job', id: selected });
          if (!stopped) setJob(current);
        }
      } catch (e) {
        if (!stopped) setError(String(e));
      } finally { inFlight = false; }
    };
    void refresh();
    const timer = window.setInterval(refresh, 4000);
    return () => { stopped = true; window.clearInterval(timer); };
  }, [selected]);

  const perform = async (action: () => Promise<void>) => {
    if (pending.current) return;
    pending.current = true;
    setBusy(true); setError(''); setNotice('');
    try {
      await action();
      setSnapshot(await call<Snapshot>({ action: 'snapshot' }));
    } catch (e) {
      setError(String(e));
      window.requestAnimationFrame(() => errorBox.current?.focus());
    } finally { pending.current = false; setBusy(false); }
  };

  const add = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    void perform(async () => {
      await call({ action: 'add', provider, label: label.trim() });
      setLabel('');
      setNotice('Perfil cadastrado. Use “Entrar” para autorizar essa conta no navegador oficial.');
    });
  };
  const run = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    void perform(async () => {
      const result = await call<{ id: string }>({ action: 'run', provider, model: model.trim(), cwd: cwd.trim(), prompt });
      setSelected(result.id); setJob(null);
      setNotice('Tarefa iniciada. A troca mantém o serviço e o modelo selecionados.');
    });
  };
  const profiles = snapshot.profiles.filter(p => p.provider === provider);
  const jobs = snapshot.jobs.filter(j => j.provider === provider);

  return <div lang="pt-BR" className="flex-1 overflow-auto p-5 md:p-8">
    <div className="max-w-6xl mx-auto space-y-6">
      <header className="flex items-start gap-3">
        <div className="p-3 rounded-2xl bg-blue-500/10 text-blue-600 dark:text-blue-400"><Bot aria-hidden="true" size={26} /></div>
        <div><h1 className="text-2xl font-bold">Agentes</h1><p className="text-gray-600 dark:text-gray-400 mt-1">Suas contas Claude e ChatGPT, com os clientes e modelos originais.</p></div>
      </header>
      <fieldset className="flex flex-wrap gap-3"><legend className="text-sm font-medium mb-2">Escolha o serviço desta tarefa</legend>
        {(['claude', 'codex'] as const).map(p => <label key={p} htmlFor={`service-${p}`} className={`${secondary} cursor-pointer ${provider === p ? 'bg-blue-500/10 border-blue-500' : ''}`}>
          <input id={`service-${p}`} type="radio" name="native-service" value={p} checked={provider === p} onChange={() => {
            setProvider(p); setModel(p === 'claude' ? 'sonnet' : ''); setSelected(''); setJob(null);
          }} />{serviceName(p)}</label>)}
        <button type="button" className={secondary} onClick={() => navigate('/api-providers')}>APIs NVIDIA</button>
      </fieldset>
      {error && <div ref={errorBox} tabIndex={-1} role="alert" className="rounded-xl border border-red-400 bg-red-500/10 text-red-800 dark:text-red-200 p-4">{error}</div>}
      <p role="status" className="text-sm text-blue-700 dark:text-blue-300 min-h-5">{notice}</p>
      <div className="grid lg:grid-cols-2 gap-6">
        <section aria-labelledby="native-accounts-title" className="rounded-2xl border border-gray-200 dark:border-gray-700 bg-white dark:bg-base-200/50 p-5 space-y-5">
          <div><h2 id="native-accounts-title" className="font-semibold text-lg">Contas de {serviceName(provider)}</h2>
            <p className="text-sm text-gray-600 dark:text-gray-400 mt-1">Cada perfil tem um login separado. Senhas e tokens ficam com o cliente oficial.</p></div>
          <form onSubmit={add} aria-labelledby="native-add-title" className="space-y-2">
            <label id="native-add-title" htmlFor="native-label" className="block text-sm font-medium">Nome do perfil</label>
            <div className="flex flex-wrap gap-2"><input id="native-label" name="label" required maxLength={80} value={label} onChange={e => setLabel(e.target.value)} className={`${field} flex-1 min-w-40`} placeholder="Ex.: Pessoal 1" />
              <button type="submit" disabled={busy} className={secondary}><UserPlus size={17} aria-hidden="true" />Cadastrar</button></div>
          </form>
          {profiles.length === 0 ? <p className="text-sm py-6 text-center text-gray-500">Cadastre sua primeira conta para começar.</p> : <ul className="space-y-3">
            {profiles.map(p => <li key={p.id} className="rounded-xl border border-gray-200 dark:border-gray-700 p-4 space-y-3">
              <div className="flex justify-between gap-3"><h3 className="font-medium break-all">{p.label}</h3>
                <span className="text-xs whitespace-nowrap">{!p.enabled ? 'Desativada' : p.depleted ? 'Cota esgotada' : 'Habilitada'}</span></div>
              <p className="text-xs text-gray-600 dark:text-gray-400 break-all">{auth[p.id] || 'Login ainda não verificado nesta janela.'}</p>
              <div className="flex flex-wrap gap-2">
                <button type="button" disabled={busy} className={secondary} aria-label={`Entrar em ${p.label}`} onClick={() => void perform(async () => {
                  await call({ action: 'login', id: p.id });
                  setNotice('Conclua o login no navegador oficial e depois clique em “Verificar login” neste perfil.');
                })}><LogIn size={16} aria-hidden="true" />Entrar</button>
                <button type="button" disabled={busy} className={secondary} aria-label={`Verificar login de ${p.label}`} onClick={() => void perform(async () => {
                  const result = await call<{ authenticated: boolean; message: string }>({ action: 'auth', id: p.id });
                  const message = `${result.authenticated ? 'Conectada' : 'Não autenticada'}: ${result.message}`;
                  setAuth(previous => ({ ...previous, [p.id]: message })); setNotice(message);
                })}><RefreshCw size={16} aria-hidden="true" />Verificar login</button>
                <button type="button" disabled={busy} className={secondary} aria-label={`${p.enabled ? 'Desativar' : 'Ativar'} ${p.label}`} onClick={() => void perform(async () => {
                  await call({ action: 'update', id: p.id, enabled: !p.enabled });
                })}>{p.enabled ? 'Desativar' : 'Ativar'}</button>
                {!!p.depleted && <button type="button" disabled={busy} className={secondary} onClick={() => void perform(async () => {
                  await call({ action: 'update', id: p.id, depleted: false }); setNotice('Perfil liberado para nova tentativa após renovação da cota.');
                })}>Liberar após renovar cota<span className="sr-only"> de {p.label}</span></button>}
              </div>
            </li>)}
          </ul>}
          <p className="text-xs text-gray-600 dark:text-gray-400">Ao esgotar, a conta fica suspensa. Após a renovação, libere-a para novas tentativas. Falhas de rede ou login não disparam trocas.</p>
        </section>
        <section aria-labelledby="native-task-title" className="rounded-2xl border border-gray-200 dark:border-gray-700 bg-white dark:bg-base-200/50 p-5 space-y-4">
          <div><h2 id="native-task-title" className="font-semibold text-lg">Tarefa com troca automática</h2>
            <p className="text-sm text-gray-600 dark:text-gray-400 mt-1">O supervisor alterna entre as contas desse serviço quando o cliente confirma que a cota acabou.</p></div>
          <form onSubmit={run} aria-labelledby="native-task-title" className="space-y-4">
            <div><label htmlFor="native-model" className="block text-sm font-medium mb-1">Modelo nativo</label>
              <input id="native-model" name="model" required maxLength={120} value={model} onChange={e => setModel(e.target.value)} spellCheck={false} autoCapitalize="none" className={field} aria-describedby="native-model-help" />
              <p id="native-model-help" className="text-xs text-gray-600 dark:text-gray-400 mt-1">Informe um modelo disponível na sua assinatura. O mesmo identificador será mantido na troca.</p></div>
            <div><label htmlFor="native-folder" className="block text-sm font-medium mb-1">Pasta de trabalho</label>
              <div className="flex gap-2"><input id="native-folder" name="cwd" required value={cwd} onChange={e => setCwd(e.target.value)} spellCheck={false} className={`${field} min-w-0`} />
                {isTauri() && <button type="button" className={secondary} onClick={() => void perform(async () => {
                  const directory = await open({ directory: true, multiple: false });
                  if (typeof directory === 'string') setCwd(directory);
                })}>Selecionar</button>}</div></div>
            <div><label htmlFor="native-prompt" className="block text-sm font-medium mb-1">O que o agente deve fazer?</label>
              <textarea id="native-prompt" name="prompt" required maxLength={100000} rows={5} value={prompt} onChange={e => setPrompt(e.target.value)} className={`${field} resize-y`} /></div>
            <button type="submit" disabled={busy} className="inline-flex items-center gap-2 px-4 py-3 rounded-xl bg-blue-600 hover:bg-blue-700 text-white disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-blue-500"><Play size={17} aria-hidden="true" />Executar com troca automática</button>
          </form>
          <p className="text-xs text-gray-600 dark:text-gray-400">A troca vale para tarefas iniciadas aqui. Janelas externas abertas mantêm suas contas. As permissões dos clientes continuam valendo.</p>
        </section>
      </div>
      <section aria-labelledby="native-output-title" className="rounded-2xl border border-gray-200 dark:border-gray-700 p-5 space-y-3">
        <div className="flex flex-wrap justify-between items-center gap-3"><h2 id="native-output-title" className="font-semibold text-lg">Execução e resultado</h2>
          <p role="status" className="text-sm">{job ? statusText[job.status] || job.status : 'Selecione uma tarefa para acompanhar.'}</p>
          {job && ['queued', 'running'].includes(job.status) && <button type="button" disabled={busy} className={secondary} onClick={() => void perform(async () => {
            await call({ action: 'cancel', id: job.id }); setNotice('Cancelamento solicitado.');
          })}><Square size={16} aria-hidden="true" />Cancelar tarefa</button>}</div>
        <label htmlFor="native-history" className="block text-sm font-medium">Histórico de tarefas</label>
        <select id="native-history" name="history" value={selected} onChange={e => { setSelected(e.target.value); setJob(null); }} className={field}>
          <option value="">Selecione uma tarefa</option>{jobs.map(j => <option key={j.id} value={j.id}>{j.model} — {statusText[j.status] || j.status} — {j.id.slice(0, 8)}</option>)}
        </select>
        <pre tabIndex={0} aria-label="Saída da tarefa selecionada" className="p-4 rounded-xl bg-slate-950 text-slate-100 text-xs whitespace-pre-wrap break-words min-h-32 max-h-96 overflow-auto focus-visible:outline focus-visible:outline-blue-500">{job?.output || 'Os resultados e as trocas de conta aparecerão aqui.'}</pre>
      </section>
    </div>
  </div>;
}
