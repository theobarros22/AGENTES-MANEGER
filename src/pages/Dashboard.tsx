import ConnectedAccounts from '../components/dashboard/ConnectedAccounts';
import { motion } from 'framer-motion';
import {
    AlertTriangle,
    ArrowRight,
    Calendar,
    Clock,
    RefreshCw,
    Scale,
    ShieldAlert,
} from 'lucide-react';
import { ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useNavigate } from 'react-router-dom';
import AddAccountDialog from '../components/accounts/AddAccountDialog';
import { showToast } from '../components/common/ToastContainer';
import BestAccounts from '../components/dashboard/BestAccounts';
import { extractGroupQuotaPercentage, findImageQuotaModel, findQuotaModel } from '../config/modelConfig';
import CurrentAccount from '../components/dashboard/CurrentAccount';
import { useAccountStore } from '../stores/useAccountStore';
import { useConfigStore } from '../stores/useConfigStore';
import { Account } from '../types/account';
import { isAccountRestricted } from '../utils/accountStatus';
import { DashboardQuotaView } from '../utils/quotaDisplay';
import {
    ClientTarget,
    extractAccountDisplayName,
    resolveActiveClientAccount,
    resolveInitialClientTarget,
} from '../utils/dashboardGreeting';

function Dashboard() {
    const { t } = useTranslation();
    const navigate = useNavigate();
    const {
        accounts,
        currentAccount,
        activeClients,
        fetchAccounts,
        fetchCurrentAccount,
        fetchActiveClients,
        switchAccount,
        addAccount,
        refreshAllQuotas,
        loading
    } = useAccountStore();
    const { config, saveConfig } = useConfigStore();
    const qosAutoJail = !!config?.proxy?.qos_auto_jail;

    const handleToggleQoSAutoJail = async () => {
        if (!config) return;
        const nextVal = !qosAutoJail;
        try {
            await saveConfig({
                ...config,
                proxy: {
                    ...config.proxy,
                    qos_auto_jail: nextVal,
                },
            });
            showToast(
                nextVal
                    ? t('dashboard.qos_auto_jail_on', '小黑屋: 开')
                    : t('dashboard.qos_auto_jail_off', '小黑屋: 关'),
                'info'
            );
        } catch (err) {
            console.error('Failed to update QoS auto jail setting:', err);
        }
    };

    useEffect(() => {
        fetchAccounts();
        fetchCurrentAccount();
        fetchActiveClients();

        // 低频保底轮询三大客户端当前生效账号状态，仅在窗口可见时触发，主要依赖 focus/visibilitychange 即时感知
        const intervalId = setInterval(() => {
            if (document.visibilityState === 'visible') {
                fetchActiveClients();
            }
        }, 60000);

        // 窗口聚焦或恢复可见时即刻拉取最新客户端状态
        const handleFocus = () => {
            fetchActiveClients();
        };
        const handleVisibilityChange = () => {
            if (document.visibilityState === 'visible') {
                fetchActiveClients();
            }
        };
        window.addEventListener('focus', handleFocus);
        document.addEventListener('visibilitychange', handleVisibilityChange);

        return () => {
            clearInterval(intervalId);
            window.removeEventListener('focus', handleFocus);
            document.removeEventListener('visibilitychange', handleVisibilityChange);
        };
    }, []);

    const [onlyProxyPool, setOnlyProxyPool] = useState<boolean>(() => {
        const saved = localStorage.getItem('dashboard_filter_proxy_pool');
        return saved !== null ? saved === 'true' : true;
    });

    const [quotaView, setQuotaView] = useState<DashboardQuotaView>(() => {
        const saved = localStorage.getItem('dashboard_quota_view');
        return (saved === '5h' || saved === 'weekly' || saved === 'weighted') ? saved : 'weighted';
    });

    useEffect(() => {
        localStorage.setItem('dashboard_filter_proxy_pool', String(onlyProxyPool));
    }, [onlyProxyPool]);

    useEffect(() => {
        localStorage.setItem('dashboard_quota_view', quotaView);
    }, [quotaView]);

    // 全维度账号健康与配额计算矩阵 (状态由风控定生死，底座池支持仅可用账号与全部正常账号无缝切换)
    const stats = useMemo(() => {
        // 1. 账号生态健康状态分类（风控与启用状态定生死，不以额度定生死）
        // 异常账号：触发 Google 验证码/风控阻断，或配额接口返回 403 Forbidden 封禁（不含纯 disabled 停用）
        const abnormalAccounts = accounts.filter(isAccountRestricted);
        // 全量正常状态账号（彻底剔除风控异常账号）
        const normalAccounts = accounts.filter(a => !isAccountRestricted(a));
        // 完全被用户手动停用的账号 (disabled 为 true)
        const fullyDisabledAccounts = normalAccounts.filter(
            a => a.disabled
        );
        // 可用正常账号（非异常且未停用，可供客户端登录或调度）
        const availableAccounts = normalAccounts.filter(
            a => !a.disabled
        );
        // 反代在线账号（可用且未禁用反代，真正加入反代服务池）
        const proxyOnlineAccounts = availableAccounts.filter(
            a => !a.proxy_disabled
        );
        // 仅禁用反代的正常账号 (未停用但禁用了反代)
        const proxyDisabledAccounts = availableAccounts.filter(
            a => a.proxy_disabled
        );

        // 依据按钮状态选择底座统计池：默认看反代在线账号，切换看全部可用账号
        const basePool = onlyProxyPool
            ? (proxyOnlineAccounts.length > 0 ? proxyOnlineAccounts : availableAccounts)
            : availableAccounts;

        // 2. 单账号配额提取辅助函数
        const get5hQuota = (a: Account, modelKey: 'gemini-pro' | 'gemini-image' | 'claude'): number | null => {
            const isClaude = modelKey === 'claude';
            if (isClaude) {
                const hasClaude = a.quota?.models?.some(m => {
                    const n = m.name.toLowerCase();
                    return !n.includes('-disabled') && !n.endsWith('_disabled') && !(m as any).disabled && (n.startsWith('claude') || n.startsWith('gpt'));
                });
                if (!hasClaude) return null;
            }
            // 优先从 quota_groups 提取原生 5H 滚动配额桶（自动隔离 Gemini 4+ 专属桶）
            const group5h = extractGroupQuotaPercentage(a.quota, isClaude ? 'claude' : 'gemini', '5h');
            if (group5h !== null) {
                return group5h;
            }
            if (modelKey === 'gemini-image') {
                return findImageQuotaModel(a.quota?.models)?.percentage ?? null;
            }
            return findQuotaModel(a.quota?.models, modelKey)?.percentage ?? null;
        };

        const getWeeklyQuota = (a: Account, modelKey: 'gemini-pro' | 'gemini-image' | 'claude'): number | null => {
            const isClaude = modelKey === 'claude';
            if (isClaude) {
                const hasClaude = a.quota?.models?.some(m => {
                    const n = m.name.toLowerCase();
                    return !n.includes('-disabled') && !n.endsWith('_disabled') && !(m as any).disabled && (n.startsWith('claude') || n.startsWith('gpt'));
                });
                if (!hasClaude) return null;
            }
            return extractGroupQuotaPercentage(a.quota, isClaude ? 'claude' : 'gemini', 'weekly');
        };

        // 计算目标底座池在指定模型下的综合指标（5H均值、周配额均值、周配额熔断加权，以及受周额度木桶约束后的 5H 均值）
        const computeMetrics = (modelKey: 'gemini-pro' | 'gemini-image' | 'claude') => {
            const pool = basePool;
            if (pool.length === 0) {
                return {
                    avg5h: 0,
                    constrainedAvg5h: 0,
                    avgWeekly: 0,
                    weightedEffective: 0,
                    zeroWeeklyCount: 0,
                    coolingCount: 0,
                    cappedCount: 0,
                };
            }

            let sum5h = 0, count5h = 0;
            let sumConstrained5h = 0, countConstrained5h = 0;
            let sumWeekly = 0, countWeekly = 0;
            let sumWeighted = 0, totalWeight = 0;
            let zeroWeeklyCount = 0;
            let coolingCount = 0;
            let cappedCount = 0;

            for (const a of pool) {
                const q5h = get5hQuota(a, modelKey);
                const qWeekly = getWeeklyQuota(a, modelKey);

                if (q5h === null && qWeekly === null) {
                    continue;
                }

                if (q5h !== null && q5h >= 0) {
                    sum5h += q5h;
                    count5h++;
                }

                if (qWeekly !== null && qWeekly >= 0) {
                    sumWeekly += qWeekly;
                    countWeekly++;
                    if (qWeekly <= 0) {
                        zeroWeeklyCount++;
                    }
                }

                // 1. 双向木桶约束计算：5H 受周额度硬顶约束
                let constrained5h = q5h ?? (qWeekly ?? 0);
                if (qWeekly !== null && qWeekly <= 0) {
                    constrained5h = 0; // 周见底熔断
                } else if (qWeekly !== null && q5h !== null && qWeekly < q5h) {
                    constrained5h = qWeekly; // 被周额度硬顶压制
                    cappedCount++;
                }
                sumConstrained5h += constrained5h;
                countConstrained5h++;

                // 2. 双向木桶约束计算：周额度受 5H 瞬时冷却约束统计
                if (qWeekly !== null && qWeekly > 0 && q5h !== null && q5h <= 0) {
                    coolingCount++;
                }

                // 3. 核心短板特殊处理：周配额见底(0%)时，上游必然拒绝，实际可用额度熔断归 0！
                let effectiveVal = q5h ?? 0;
                if (qWeekly !== null && qWeekly <= 0) {
                    effectiveVal = 0;
                } else if (qWeekly !== null && q5h !== null) {
                    effectiveVal = Math.min(q5h, qWeekly);
                } else if (qWeekly !== null) {
                    effectiveVal = qWeekly;
                }

                // 套餐权重加权 (ULTRA 2.0, PRO 1.5, PLUS 1.25, FREE 1.0)
                const tier = (a.quota?.subscription_tier || '').toUpperCase();
                const weight = tier.includes('ULTRA') ? 2.0 : tier.includes('PRO') ? 1.5 : tier.includes('PLUS') ? 1.25 : 1.0;
                sumWeighted += effectiveVal * weight;
                totalWeight += weight;
            }

            return {
                avg5h: count5h > 0 ? Math.round(sum5h / count5h) : 0,
                constrainedAvg5h: countConstrained5h > 0 ? Math.round(sumConstrained5h / countConstrained5h) : 0,
                avgWeekly: countWeekly > 0 ? Math.round(sumWeekly / countWeekly) : 0,
                weightedEffective: totalWeight > 0 ? Math.round(sumWeighted / totalWeight) : 0,
                hasActivePool: count5h > 0 || countWeekly > 0,
                zeroWeeklyCount,
                coolingCount,
                cappedCount,
            };
        };

        const gemini = computeMetrics('gemini-pro');
        const geminiImage = computeMetrics('gemini-image');
        const claude = computeMetrics('claude');

        return {
            total: accounts.length,
            available: availableAccounts.length,
            proxyOnline: proxyOnlineAccounts.length,
            proxyDisabled: proxyDisabledAccounts.length,
            fullyDisabled: fullyDisabledAccounts.length,
            disabled: fullyDisabledAccounts.length + proxyDisabledAccounts.length,
            abnormal: abnormalAccounts.length,
            normalCount: normalAccounts.length,
            basePoolCount: basePool.length,
            gemini,
            geminiImage,
            claude,
        };
    }, [accounts, onlyProxyPool]);

    const geminiQuotaValue = quotaView === '5h'
        ? stats.gemini.avg5h
        : quotaView === 'weekly'
            ? stats.gemini.avgWeekly
            : stats.gemini.weightedEffective;
    const geminiQuotaLabel = quotaView === '5h'
        ? t('dashboard.view_mode_5h', '5小时滚动可用')
        : quotaView === 'weekly'
            ? t('dashboard.view_mode_weekly', '7天周配额均值')
            : t('dashboard.view_mode_weighted', '综合加权可用');

    const hasClaudePool = stats.claude.hasActivePool;
    const claudeQuotaValue = !hasClaudePool
        ? null
        : quotaView === '5h'
            ? stats.claude.avg5h
            : quotaView === 'weekly'
                ? stats.claude.avgWeekly
                : stats.claude.weightedEffective;
    const claudeQuotaLabel = quotaView === '5h'
        ? t('dashboard.view_mode_5h', '5小时滚动可用')
        : quotaView === 'weekly'
            ? t('dashboard.view_mode_weekly', '7天周配额均值')
            : t('dashboard.view_mode_weighted', '综合加权可用');

    const isSwitchingRef = useRef(false);

    const handleSwitch = async (accountId: string, targetIde?: string) => {
        if (loading || isSwitchingRef.current) return;

        isSwitchingRef.current = true;
        console.log('[Dashboard] handleSwitch called for', accountId, 'targetIde:', targetIde);
        try {
            await switchAccount(accountId, targetIde);
            showToast(t('dashboard.toast.switch_success'), 'success');
        } catch (error) {
            console.error('切换账号失败:', error);
            showToast(`${t('dashboard.toast.switch_error')}: ${error}`, 'error');
        } finally {
            setTimeout(() => {
                isSwitchingRef.current = false;
            }, 1000);
        }
    };

    const handleAddAccount = async (
        email: string,
        refreshToken: string,
        proxyOptions?: { proxyId?: string; strictProxy?: boolean }
    ) => {
        await addAccount(email, refreshToken, proxyOptions);
        await fetchAccounts(); // 刷新列表
    };

    const [isRefreshing, setIsRefreshing] = useState(false);
    const [selectedClient, setSelectedClient] = useState<ClientTarget>(() =>
        resolveInitialClientTarget(activeClients)
    );
    const hasManualClientSelectionRef = useRef(false);

    useEffect(() => {
        if (!hasManualClientSelectionRef.current) {
            setSelectedClient(resolveInitialClientTarget(activeClients));
        }
    }, [activeClients]);

    const handleSelectClient = (client: ClientTarget) => {
        hasManualClientSelectionRef.current = true;
        setSelectedClient(client);
    };

    const greetingName = useMemo(() => {
        const activeAccount =
            resolveActiveClientAccount(selectedClient, accounts, activeClients, currentAccount) ||
            currentAccount;
        return extractAccountDisplayName(activeAccount);
    }, [selectedClient, accounts, activeClients, currentAccount]);

    const handleRefreshPool = async () => {
        if (accounts.length === 0) return;

        setIsRefreshing(true);
        try {
            await refreshAllQuotas();
            await fetchCurrentAccount();
            showToast(t('dashboard.toast.refresh_success'), 'success');
        } catch (error) {
            console.error('[Dashboard] Refresh failed:', error);
            showToast(`${t('dashboard.toast.refresh_error')}: ${error}`, 'error');
        } finally {
            setIsRefreshing(false);
        }
    };

    const pct = (part: number, whole: number) => Math.round((part / (whole || 1)) * 100);
    const healthRate = pct(stats.available, stats.total);
    const pausedCount = Math.max(0, stats.total - stats.available - stats.abnormal);

    const viewOptions: { value: DashboardQuotaView; label: string; title: string; icon: typeof Clock }[] = [
        {
            value: 'weighted',
            label: t('dashboard.view_mode_weighted', '综合加权'),
            title: t('dashboard.view_mode_weighted_title', '综合加权可用 (5H滚动与周配额木桶短板)'),
            icon: Scale,
        },
        {
            value: '5h',
            label: t('dashboard.view_mode_5h', '5H 滚动'),
            title: t('dashboard.view_mode_title_5h', '5H 滚动：近 5 小时冲刺可用度 (受周配额硬顶约束)'),
            icon: Clock,
        },
        {
            value: 'weekly',
            label: t('dashboard.view_mode_weekly', '7天周配额'),
            title: t('dashboard.view_mode_title_weekly', '7天周配额：本周宏观总预算 (受 5H 瞬时冷却阀门约束)'),
            icon: Calendar,
        },
    ];

    return (
        <div className="h-full w-full overflow-y-auto">
            <motion.div
                initial={{ opacity: 0, y: 6 }}
                animate={{ opacity: 1, y: 0 }}
                transition={{ duration: 0.3, ease: [0.22, 1, 0.36, 1] }}
                style={{ position: 'relative', zIndex: 1 }}
                className="px-6 pt-4 pb-8 space-y-6 max-w-7xl mx-auto"
            >
                {/* Header: the page name, the account in use and the two page-level actions */}
                <header className="flex flex-col sm:flex-row sm:items-end justify-between gap-4">
                    <div className="min-w-0">
                        <h1 className="text-[28px] leading-tight font-medium text-night-950 dark:text-night-50">
                            {t('nav.dashboard', 'Dashboard')}
                        </h1>
                        {greetingName && (
                            <p className="mt-1 flex items-center gap-2 text-sm text-night-600 dark:text-night-400">
                                <span
                                    className={`live-dot ${stats.proxyOnline > 0 ? 'text-emerald-500 dark:text-emerald-400' : 'text-night-400 dark:text-night-600'}`}
                                    aria-hidden="true"
                                />
                                <span className="truncate">{greetingName}</span>
                            </p>
                        )}
                    </div>

                    <div className="flex items-center gap-2">
                        <button
                            type="button"
                            className="h-9 px-4 rounded-lg text-sm flex items-center gap-2 bg-white text-night-950 border border-night-950/[0.08] hover:bg-night-50 dark:bg-night-800 dark:text-night-100 dark:border-white/[0.08] dark:hover:bg-[#2c2f31] dark:shadow-[inset_0_1px_0_rgba(255,255,255,0.06)] transition-[background-color,transform] disabled:opacity-50 disabled:cursor-not-allowed active:scale-[0.98]"
                            onClick={handleRefreshPool}
                            disabled={isRefreshing || accounts.length === 0}
                            title={isRefreshing ? t('dashboard.refreshing') : t('accounts.refresh_all', 'Refresh All')}
                        >
                            <RefreshCw className={`w-4 h-4 ${isRefreshing ? 'animate-spin' : ''}`} strokeWidth={1.5} aria-hidden="true" />
                            <span className="hidden sm:inline">
                                {isRefreshing ? t('dashboard.refreshing') : t('accounts.refresh_all', 'Refresh All')}
                            </span>
                        </button>
                        <AddAccountDialog onAdd={handleAddAccount} />
                    </div>
                </header>

                {/* Every connected account, per service: Antigravity pool, Claude Code and Codex */}
                <ConnectedAccounts accounts={accounts} currentId={currentAccount?.id} />

                {/* Controls: which quota window, which pool, and the auto quarantine switch */}
                <div className="flex flex-wrap items-center gap-2 select-none">
                    <Segmented ariaLabel={t('dashboard.view_mode_weighted', '综合加权')}>
                        {viewOptions.map(({ value, label, title, icon: Icon }) => (
                            <SegmentButton key={value} active={quotaView === value} onClick={() => setQuotaView(value)} title={title}>
                                <Icon className="w-4 h-4" strokeWidth={1.5} aria-hidden="true" />
                                <span>{label}</span>
                            </SegmentButton>
                        ))}
                    </Segmented>

                    <Segmented ariaLabel={t('dashboard.btn_title_proxy_online', 'Pool')}>
                        <SegmentButton
                            active={onlyProxyPool}
                            onClick={() => setOnlyProxyPool(true)}
                            title={t('dashboard.btn_title_proxy_online', '当前：仅统计参与反代分发的在线账号配额')}
                        >
                            {t('dashboard.btn_proxy_online', { count: stats.proxyOnline, defaultValue: `反代账号 (${stats.proxyOnline})` })}
                        </SegmentButton>
                        <SegmentButton
                            active={!onlyProxyPool}
                            onClick={() => setOnlyProxyPool(false)}
                            title={t('dashboard.btn_title_all_available', '当前：统计所有正常未停用的可用账号配额')}
                        >
                            {t('dashboard.btn_all_available', { count: stats.available, defaultValue: `可用账号 (${stats.available})` })}
                        </SegmentButton>
                    </Segmented>

                    <button
                        type="button"
                        role="switch"
                        aria-checked={qosAutoJail}
                        onClick={handleToggleQoSAutoJail}
                        className="h-9 px-3 rounded-lg text-[13px] flex items-center gap-2 border border-night-950/[0.08] dark:border-white/[0.08] text-night-600 dark:text-night-400 hover:text-night-950 dark:hover:text-night-50 hover:bg-night-100 dark:hover:bg-night-800 transition-colors"
                        title={
                            qosAutoJail
                                ? t('dashboard.qos_auto_jail_enabled_tip', '当前：已开启自动限流进小黑屋。遇响应过长的限速账号将自动隔离并解绑会话（点击关闭）')
                                : t('dashboard.qos_auto_jail_disabled_tip', '当前：已关闭自动小黑屋。直接忽略校验时长，不因首字延迟过长标记疑似限速或解绑会话（点击开启）')
                        }
                    >
                        <ShieldAlert className="w-4 h-4" strokeWidth={1.5} aria-hidden="true" />
                        <span>{t('dashboard.qos_auto_jail', '自动小黑屋')}</span>
                        <span className={`keycap ${qosAutoJail ? '!text-amber-700 dark:!text-amber-300 !border-amber-500/40' : ''}`}>
                            {qosAutoJail ? t('dashboard.qos_auto_jail_badge_on', '开') : t('dashboard.qos_auto_jail_badge_off', '关')}
                        </span>
                    </button>
                </div>

                {/* Compact stats: numbers only, each with what it compares to */}
                <div className="grid grid-cols-1 sm:grid-cols-3 gap-4">
                    <StatCard
                        label={t('dashboard.available_accounts', '可用账号')}
                        value={stats.available}
                        unit={`/ ${stats.total}`}
                        note={
                            stripSymbol(
                                stats.proxyOnline > 0
                                    ? t('dashboard.proxy_joined_pool', { count: stats.proxyOnline, defaultValue: `${stats.proxyOnline} 个账号已加入反代服务池` })
                                    : t('dashboard.disabled_accounts_desc', '手动停用/待开启')
                            )
                        }
                        action={{ label: t('dashboard.view_all_accounts', '查看账号'), onClick: () => navigate('/accounts') }}
                    />
                    <StatCard
                        label={t('dashboard.health_available_rate', '健康可用率')}
                        value={`${healthRate}%`}
                        note={`${stats.available} ${t('dashboard.available_accounts', '可用').toLowerCase()} · ${pausedCount} ${t('dashboard.disabled_accounts', '停用').toLowerCase()} · ${stats.abnormal} ${t('dashboard.abnormal_accounts', '异常').toLowerCase()}`}
                        share={{ available: stats.available, paused: pausedCount, abnormal: stats.abnormal, total: stats.total }}
                    />
                    <StatCard
                        label={t('dashboard.abnormal_accounts', '异常账号')}
                        value={stats.abnormal}
                        tone={stats.abnormal > 0 ? 'negative' : 'neutral'}
                        note={
                            stats.abnormal > 0
                                ? stripSymbol(t('dashboard.abnormal_accounts_has_risk', '需处理风控验证 / 封禁'))
                                : stripSymbol(t('dashboard.abnormal_accounts_no_risk', '零风控异常账号'))
                        }
                        action={
                            stats.abnormal > 0
                                ? { label: t('dashboard.view_all_accounts', '查看账号'), onClick: () => navigate('/accounts', { state: { filter: 'abnormal' } }), title: t('dashboard.view_abnormal_accounts') }
                                : undefined
                        }
                    />
                </div>

                {/* The moment of this screen: how much model capacity the pool has left */}
                <section className="rounded-2xl border border-night-950/[0.08] dark:border-white/[0.08] bg-white dark:bg-night-900">
                    <div className="grid grid-cols-1 lg:grid-cols-2 divide-y lg:divide-y-0 lg:divide-x divide-night-950/[0.08] dark:divide-white/[0.08]">
                        <CapacityPanel
                            title={t('accounts.quota_group_gemini', 'Gemini 模型')}
                            caption={t('dashboard.gemini_group_desc', '包含 Pro / Flash / 绘图')}
                            value={geminiQuotaValue}
                            valueLabel={geminiQuotaLabel}
                            fiveHour={stats.gemini.avg5h}
                            weekly={stats.gemini.avgWeekly}
                            view={quotaView}
                            onSelectView={setQuotaView}
                            exhausted={stats.gemini.zeroWeeklyCount}
                            labels={{
                                fiveHour: t('dashboard.view_mode_5h', '5H 滚动'),
                                weekly: t('dashboard.view_mode_weekly', '7天周配额'),
                                sufficient: t('dashboard.quota_sufficient_short', '充足'),
                                tight: t('dashboard.quota_tight_short', '偏紧'),
                                exhausted: t('dashboard.circuit_break', '熔断'),
                            }}
                        />
                        <CapacityPanel
                            title={t('accounts.quota_group_claude', 'Claude & GPT')}
                            caption={t('dashboard.claude_group_desc', '第三方多模态池')}
                            value={claudeQuotaValue}
                            valueLabel={claudeQuotaLabel}
                            fiveHour={stats.claude.avg5h}
                            weekly={stats.claude.avgWeekly}
                            view={quotaView}
                            onSelectView={setQuotaView}
                            exhausted={stats.claude.zeroWeeklyCount}
                            labels={{
                                fiveHour: t('dashboard.view_mode_5h', '5H 滚动'),
                                weekly: t('dashboard.view_mode_weekly', '7天周配额'),
                                sufficient: t('dashboard.quota_sufficient_short', '充足'),
                                tight: t('dashboard.quota_tight_short', '偏紧'),
                                exhausted: t('dashboard.circuit_break', '熔断'),
                            }}
                        />
                    </div>
                </section>

                {/* Account in use and the recommended switch */}
                <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
                    <CurrentAccount
                        account={currentAccount}
                        accounts={accounts}
                        activeClients={activeClients}
                        selectedClient={selectedClient}
                        onSelectClient={handleSelectClient}
                        onSwitch={(targetIde) => navigate('/accounts', { state: { targetIde } })}
                    />
                    <BestAccounts
                        accounts={accounts}
                        currentAccountId={currentAccount?.id}
                        activeClients={activeClients}
                        selectedClient={selectedClient}
                        onSelectClient={handleSelectClient}
                        onSwitch={handleSwitch}
                    />
                </div>
            </motion.div>
        </div>
    );
}

/** Some locale strings carry a leading ✓ or ⚠; the screen shows status with color, not symbols. */
function stripSymbol(text: string) {
    return text.replace(/^[\s✓✔⚠️!]+/u, '');
}

function Segmented({ children, ariaLabel }: { children: ReactNode; ariaLabel: string }) {
    return (
        <div
            role="group"
            aria-label={ariaLabel}
            className="h-9 flex items-center gap-0.5 p-0.5 rounded-[10px] border border-night-950/[0.08] dark:border-white/[0.08] bg-night-100/60 dark:bg-night-900"
        >
            {children}
        </div>
    );
}

function SegmentButton({ active, onClick, title, children }: { active: boolean; onClick: () => void; title?: string; children: ReactNode }) {
    return (
        <button
            type="button"
            aria-pressed={active}
            onClick={onClick}
            title={title}
            className={`h-full px-3 rounded-lg text-[13px] flex items-center gap-2 transition-colors ${
                active
                    ? 'bg-white text-night-950 shadow-[0_1px_2px_rgba(0,0,0,0.05)] dark:bg-night-800 dark:text-night-50 dark:shadow-[inset_0_1px_0_rgba(255,255,255,0.06)]'
                    : 'text-night-600 hover:text-night-950 dark:text-night-400 dark:hover:text-night-100'
            }`}
        >
            {children}
        </button>
    );
}

interface StatCardProps {
    label: string;
    value: ReactNode;
    unit?: string;
    note: string;
    tone?: 'neutral' | 'negative';
    action?: { label: string; onClick: () => void; title?: string };
    share?: { available: number; paused: number; abnormal: number; total: number };
}

function StatCard({ label, value, unit, note, tone = 'neutral', action, share }: StatCardProps) {
    return (
        <div className="rounded-2xl border border-night-950/[0.08] dark:border-white/[0.08] bg-white dark:bg-night-900 p-5 flex flex-col gap-3 min-h-[148px]">
            <div className="flex items-center justify-between gap-2">
                <span className="text-[13px] text-night-600 dark:text-night-400">{label}</span>
                {action && (
                    <button
                        type="button"
                        onClick={action.onClick}
                        title={action.title}
                        className="h-6 px-2 -mr-2 rounded-md text-xs text-night-600 dark:text-night-400 hover:text-night-950 dark:hover:text-night-50 hover:bg-night-100 dark:hover:bg-night-800 flex items-center gap-1 transition-colors"
                    >
                        <span>{action.label}</span>
                        <ArrowRight className="w-3.5 h-3.5" strokeWidth={1.5} aria-hidden="true" />
                    </button>
                )}
            </div>
            <div className="flex items-baseline gap-2">
                <span
                    className={`text-[32px] leading-none font-medium tabular-nums ${
                        tone === 'negative' ? 'text-red-600 dark:text-[#e5484d]' : 'text-night-950 dark:text-night-50'
                    }`}
                >
                    {value}
                </span>
                {unit && <span className="text-sm tabular-nums text-night-500">{unit}</span>}
            </div>
            {share && share.total > 0 && (
                <div className="flex h-1.5 w-full gap-0.5 overflow-hidden rounded-full" aria-hidden="true">
                    {share.available > 0 && <div className="h-full rounded-full bg-emerald-500 dark:bg-[#4cc38a]" style={{ flexGrow: share.available }} />}
                    {share.paused > 0 && <div className="h-full rounded-full bg-night-300 dark:bg-night-700" style={{ flexGrow: share.paused }} />}
                    {share.abnormal > 0 && <div className="h-full rounded-full bg-red-500 dark:bg-[#e5484d]" style={{ flexGrow: share.abnormal }} />}
                </div>
            )}
            <p className="mt-auto text-xs text-night-500 dark:text-night-500 truncate" title={note}>{note}</p>
        </div>
    );
}

interface CapacityPanelProps {
    title: string;
    caption: string;
    value: number | null;
    valueLabel: string;
    fiveHour: number;
    weekly: number;
    view: DashboardQuotaView;
    onSelectView: (view: DashboardQuotaView) => void;
    exhausted: number;
    labels: { fiveHour: string; weekly: string; sufficient: string; tight: string; exhausted: string };
}

function CapacityPanel({ title, caption, value, valueLabel, fiveHour, weekly, view, onSelectView, exhausted, labels }: CapacityPanelProps) {
    const status = value === null ? null : value >= 50 ? 'ok' : 'tight';
    return (
        <div className="p-6 flex flex-col gap-6">
            <div className="flex items-start justify-between gap-4">
                <div className="min-w-0">
                    <h2 className="text-[15px] font-medium text-night-950 dark:text-night-50">{title}</h2>
                    <p className="mt-0.5 text-xs text-night-500">{caption}</p>
                </div>
                {status && (
                    <span className="flex items-center gap-2 text-xs text-night-600 dark:text-night-400 shrink-0">
                        <span
                            className={`w-1.5 h-1.5 rounded-full ${status === 'ok' ? 'bg-emerald-500 dark:bg-[#4cc38a]' : 'bg-amber-500'}`}
                            aria-hidden="true"
                        />
                        {status === 'ok' ? labels.sufficient : labels.tight}
                    </span>
                )}
            </div>

            <div className="flex items-baseline gap-3">
                <span className="text-[56px] leading-none font-normal tracking-[-0.03em] tabular-nums text-night-950 dark:text-night-50">
                    {value === null ? '–' : value}
                    {value !== null && <span className="text-[28px] text-night-500 tracking-normal ml-1">%</span>}
                </span>
                <span className="text-[13px] text-night-600 dark:text-night-400">{valueLabel}</span>
            </div>

            <div className="space-y-3">
                <CapacityBar label={labels.fiveHour} value={fiveHour} active={view === '5h'} onClick={() => onSelectView('5h')} disabled={value === null} />
                <CapacityBar label={labels.weekly} value={weekly} active={view === 'weekly'} onClick={() => onSelectView('weekly')} disabled={value === null} />
            </div>

            {exhausted > 0 && (
                <p className="flex items-center gap-2 text-xs text-red-600 dark:text-[#e5484d]">
                    <AlertTriangle className="w-3.5 h-3.5" strokeWidth={1.5} aria-hidden="true" />
                    <span className="tabular-nums">{exhausted} {labels.exhausted}</span>
                </p>
            )}
        </div>
    );
}

function CapacityBar({ label, value, active, onClick, disabled }: { label: string; value: number; active: boolean; onClick: () => void; disabled?: boolean }) {
    const width = Math.max(0, Math.min(value, 100));
    return (
        <button
            type="button"
            onClick={onClick}
            aria-pressed={active}
            className="group w-full grid grid-cols-[96px_1fr_48px] items-center gap-4 text-left rounded-md -mx-2 px-2 py-1 hover:bg-night-100/70 dark:hover:bg-white/[0.03] transition-colors"
        >
            <span className={`text-xs ${active ? 'text-night-950 dark:text-night-50' : 'text-night-600 dark:text-night-400'}`}>{label}</span>
            <span className="relative h-1.5 rounded-full bg-night-100 dark:bg-white/[0.06] overflow-hidden">
                <span
                    className={`absolute inset-y-0 left-0 rounded-full transition-[width] duration-500 ${
                        disabled ? 'bg-transparent' : active ? 'bg-signal-600 dark:bg-signal-400' : 'bg-night-400 dark:bg-night-600'
                    }`}
                    style={{ width: `${disabled ? 0 : width}%` }}
                />
            </span>
            <span className={`font-mono text-xs text-right tabular-nums ${active ? 'text-night-950 dark:text-night-50' : 'text-night-500'}`}>
                {disabled ? '–' : `${value}%`}
            </span>
        </button>
    );
}

export default Dashboard;
