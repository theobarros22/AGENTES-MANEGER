import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { BatteryWarning, KeyRound, Play, Settings2 } from 'lucide-react';
import { request } from '../../utils/request';
import { showToast } from '../../components/common/ToastContainer';
import { call, short, type PausedTask } from './shared';

interface NativeProfile { id: string; provider: string; label: string; enabled: boolean | number }
interface Policy {
  recheckMinutes: number;
  services: Record<string, { apiReserve: boolean; hasKey: boolean; updatedAt: number | null }>;
}

const SERVICE_NAME: Record<string, string> = { claude: 'Claude Code', codex: 'Codex' };
const serviceName = (s: string) => SERVICE_NAME[s] || s;
const time = (ms: number, lang?: string) =>
  new Date(ms).toLocaleString(lang === 'pt' ? 'pt-BR' : lang, { weekday: 'short', hour: '2-digit', minute: '2-digit' });

/** Tasks stopped by an exhausted account: when they come back and how to resume by hand. */
export function QuotaPauses({ paused, actor, onChanged }: {
  paused: PausedTask[];
  actor: string;
  onChanged: () => void;
}) {
  const { t, i18n } = useTranslation();
  const [profiles, setProfiles] = useState<NativeProfile[]>([]);
  const [policy, setPolicy] = useState<Policy | null>(null);
  const [pick, setPick] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (paused.length === 0) return;
    request<{ profiles: NativeProfile[] }>('native_agents_command', { payload: { action: 'snapshot' } })
      .then(s => setProfiles(s.profiles || []))
      .catch(() => setProfiles([]));
    call<Policy>({ action: 'get_quota_policy' }).then(setPolicy).catch(() => setPolicy(null));
  }, [paused.length]);

  if (paused.length === 0) return null;

  const resume = async (taskId: string, extra: Record<string, unknown> = {}) => {
    setBusy(true);
    try {
      await call({ action: 'resume_quota', taskId, actor, ...extra });
      showToast(t('orchestration.quota.resumed'), 'success');
      onChanged();
    } catch (e) {
      showToast(String(e), 'error');
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-2">
      <div className="text-sm font-semibold">{t('orchestration.quota.title', { count: paused.length })}</div>
      {paused.map(({ taskId, title, pause }) => {
        const others = profiles.filter(p => p.provider === pause.service && !p.enabled);
        const hasKey = policy?.services[pause.service]?.hasKey && policy?.services[pause.service]?.apiReserve;
        return (
          <div key={pause.id} className="rounded-xl border border-amber-300 bg-amber-50 dark:bg-amber-900/20 p-3 space-y-2">
            <div className="flex items-start gap-2">
              <BatteryWarning className="w-4 h-4 mt-0.5 text-amber-600 shrink-0" />
              <div className="min-w-0 flex-1">
                <div className="text-sm font-medium">{title}</div>
                <div className="text-xs text-gray-600 dark:text-gray-400">
                  {t('orchestration.quota.ran_out', {
                    service: serviceName(pause.service),
                    account: pause.accountLabel ? ` (${pause.accountLabel})` : '',
                  })}
                  {' · '}
                  {pause.resetsAt
                    ? t('orchestration.quota.renews_at', { time: time(pause.resetsAt, i18n.language) })
                    : t('orchestration.quota.next_check', { time: time(pause.nextCheckAt, i18n.language) })}
                </div>
                <div className="text-xs text-gray-500">
                  {t('orchestration.quota.kept', { attempt: pause.attempt, sha: short(pause.sha || pause.headSha) })}
                </div>
                {pause.message && !pause.message.startsWith('Limite de uso') && (
                  <div className="text-xs text-amber-700 dark:text-amber-300 mt-1">{pause.message}</div>
                )}
              </div>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <button disabled={busy} onClick={() => resume(taskId)} className="btn btn-sm rounded-full bg-blue-500 hover:bg-blue-600 text-white border-none">
                <Play className="w-4 h-4" /> {t('orchestration.quota.resume_now')}
              </button>
              {others.length > 0 && (
                <>
                  <select
                    className="select select-bordered select-sm border border-gray-200 dark:border-base-300 rounded-lg"
                    value={pick[taskId] || ''}
                    onChange={e => setPick({ ...pick, [taskId]: e.target.value })}
                  >
                    <option value="">{t('orchestration.quota.pick_account', { service: serviceName(pause.service) })}</option>
                    {others.map(p => <option key={p.id} value={p.id}>{p.label}</option>)}
                  </select>
                  <button
                    disabled={busy || !pick[taskId]}
                    onClick={() => resume(taskId, { profileId: pick[taskId] })}
                    className="btn btn-sm rounded-full bg-white dark:bg-base-200 border border-gray-300 dark:border-base-300 hover:bg-gray-50"
                  >
                    {t('orchestration.quota.use_account')}
                  </button>
                </>
              )}
              {hasKey && (
                <button disabled={busy} onClick={() => resume(taskId, { useApiKey: true })} className="btn btn-sm rounded-full bg-white dark:bg-base-200 border border-gray-300 dark:border-base-300 hover:bg-gray-50">
                  <KeyRound className="w-4 h-4" /> {t('orchestration.quota.use_api')}
                </button>
              )}
            </div>
          </div>
        );
      })}
    </div>
  );
}

/** Recheck interval and the optional paid API key reserve, per service. */
export function QuotaSettings() {
  const { t } = useTranslation();
  const [policy, setPolicy] = useState<Policy | null>(null);
  const [keys, setKeys] = useState<Record<string, string>>({});
  const [recheck, setRecheck] = useState('');

  useEffect(() => {
    call<Policy>({ action: 'get_quota_policy' })
      .then(p => { setPolicy(p); setRecheck(String(p.recheckMinutes)); })
      .catch(() => setPolicy(null));
  }, []);

  const save = async (payload: Record<string, unknown>) => {
    try {
      const p = await call<Policy>({ action: 'set_quota_policy', ...payload });
      setPolicy(p);
      setKeys({});
      showToast(t('orchestration.quota.saved'), 'success');
    } catch (e) {
      showToast(String(e), 'error');
    }
  };

  if (!policy) return null;
  return (
    <details className="bg-white dark:bg-base-100 rounded-xl p-4 shadow-sm border border-gray-100 dark:border-base-200">
      <summary className="cursor-pointer font-semibold flex items-center gap-2">
        <Settings2 className="w-4 h-4" /> {t('orchestration.quota.settings')}
      </summary>
      <div className="space-y-3 mt-3 text-sm">
        <p className="text-[11px] text-gray-500">{t('orchestration.quota.settings_hint')}</p>
        <label className="flex items-center gap-2">
          <span className="text-xs text-gray-500 flex-1">{t('orchestration.quota.recheck')}</span>
          <input type="number" min={5} max={720} className="input input-bordered input-sm w-20 border border-gray-200 dark:border-base-300 rounded-lg" value={recheck} onChange={e => setRecheck(e.target.value)} />
          <button className="btn btn-xs rounded-full" onClick={() => save({ recheckMinutes: Number(recheck) })}>{t('orchestration.quota.save')}</button>
        </label>
        {Object.entries(policy.services).map(([service, s]) => (
          <div key={service} className="space-y-1 border-t border-gray-100 dark:border-base-200 pt-2">
            <div className="text-xs font-medium">{t('orchestration.quota.reserve', { service: serviceName(service) })}</div>
            <label className="flex items-center gap-2 text-xs">
              <input
                type="checkbox"
                className="toggle toggle-xs"
                checked={s.apiReserve}
                disabled={!s.hasKey}
                onChange={e => save({ service, apiReserve: e.target.checked })}
              />
              {t('orchestration.quota.reserve_on')}
            </label>
            {s.hasKey ? (
              <div className="flex items-center gap-2 text-xs text-gray-500">
                <KeyRound className="w-3 h-3" /> {t('orchestration.quota.key_saved')}
                <button className="btn btn-xs btn-ghost" onClick={() => save({ service, clearKey: true })}>{t('orchestration.quota.remove_key')}</button>
              </div>
            ) : (
              <div className="flex gap-2">
                <input
                  type="password"
                  autoComplete="off"
                  className="input input-bordered input-sm flex-1 border border-gray-200 dark:border-base-300 rounded-lg font-mono"
                  placeholder={t('orchestration.quota.key_placeholder')}
                  value={keys[service] || ''}
                  onChange={e => setKeys({ ...keys, [service]: e.target.value })}
                />
                <button className="btn btn-sm rounded-full" disabled={!keys[service]} onClick={() => save({ service, apiKey: keys[service] })}>
                  {t('orchestration.quota.save')}
                </button>
              </div>
            )}
          </div>
        ))}
      </div>
    </details>
  );
}
