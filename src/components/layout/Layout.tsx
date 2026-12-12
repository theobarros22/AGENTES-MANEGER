import { Outlet } from 'react-router-dom';
import { getCurrentWindow } from '@tauri-apps/api/window';
import Navbar from '../navbar/Navbar';
import BackgroundTaskRunner from '../common/BackgroundTaskRunner';
import ToastContainer from '../common/ToastContainer';
import { useViewStore } from '../../stores/useViewStore';
import { useAccountStore } from '../../stores/useAccountStore';
import { usePedalModeStore } from '../../stores/usePedalModeStore';
import { PedalNoticeModal } from '../pedal/PedalNoticeModal';
import { PedalBanner } from '../pedal/PedalBanner';
import MiniView from './MiniView';
import CommandPalette from '../palette/CommandPalette';
import { Suspense, useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { isTauri } from '../../utils/env';
import { ensureFullViewState } from '../../utils/windowManager';
import { getAccountTier } from '../../types/account';
import { getGroupQuotaSummaries } from '../../utils/quotaDisplay';

function PageLoading() {
    const { t } = useTranslation();
    return (
        <div role="status" aria-live="polite" className="flex-1 flex items-center justify-center">
            <span className="loading loading-spinner loading-md text-gray-400" aria-hidden="true" />
            <span className="sr-only">{t('common.loading_page', 'Loading page...')}</span>
        </div>
    );
}

function Layout() {
    const { isMiniView } = useViewStore();
    const { accounts, updateAccountPriority, toggleProxyStatus } = useAccountStore();
    const { active, checkCandidates, checkAndAutoRecover } = usePedalModeStore();
    const prevFingerprintRef = useRef<string>('');

    // 蹬额度模式：账号状态变化或配额刷新时自动检测（基于配额关键指标指纹防抖防重入）
    useEffect(() => {
        if (!accounts || accounts.length === 0) return;

        // 计算只包含账号ID、代理禁用状态以及 Gemini/Claude 配额与重置时间的特征指纹，避免由于调度优先级变更引发死循环
        const fingerprint = accounts.map(a => {
            const tier = getAccountTier(a);
            const summaries = getGroupQuotaSummaries(a.quota?.quota_groups, a.quota?.models, tier);
            const gemini = summaries.find(s => s.key === 'gemini');
            const claude = summaries.find(s => s.key === 'claude');
            return `${a.id}:${a.proxy_disabled ? 1 : 0}:${gemini?.weekly?.percentage ?? ''}:${gemini?.weekly?.resetTime ?? ''}:${claude?.weekly?.percentage ?? ''}:${claude?.weekly?.resetTime ?? ''}`;
        }).join('|') + `|active:${active}`;

        if (fingerprint === prevFingerprintRef.current) {
            return;
        }
        prevFingerprintRef.current = fingerprint;

        if (active) {
            checkAndAutoRecover(accounts, updateAccountPriority, toggleProxyStatus);
        } else {
            checkCandidates(accounts);
        }
    }, [accounts, active, checkCandidates, checkAndAutoRecover, updateAccountPriority, toggleProxyStatus]);

    // 蹬额度模式：每 60 秒定期心跳校验临期与重置倒计时
    useEffect(() => {
        const timer = setInterval(() => {
            const currentAccounts = useAccountStore.getState().accounts;
            if (!currentAccounts || currentAccounts.length === 0) return;
            const pedal = usePedalModeStore.getState();
            if (pedal.active) {
                pedal.checkAndAutoRecover(currentAccounts, updateAccountPriority, toggleProxyStatus);
            } else {
                pedal.checkCandidates(currentAccounts);
            }
        }, 60000);
        return () => clearInterval(timer);
    }, [updateAccountPriority, toggleProxyStatus]);

    // Ensure correct window state when in Full View (not Mini View)
    // This handles the case where the app was closed in Mini View (small size, no decorations)
    // and restarted (defaults to Full View state but keeps last window properties)
    useEffect(() => {
        if (!isMiniView && isTauri()) {
            ensureFullViewState();
        }
    }, [isMiniView]);

    if (!isTauri() && isMiniView) {
        return (
            <>
                <BackgroundTaskRunner />
                <ToastContainer />
                <PedalNoticeModal />
                <MiniView />
            </>
        );
    }

    return (
        <div className="h-screen flex flex-col bg-night-50 dark:bg-night-950">
            {/* 全局窗口拖拽区域 - 使用 JS 手动触发拖拽，解决 HTML 属性失效问题 */}
            <div
                className="fixed top-0 left-0 right-0 h-9"
                style={{
                    zIndex: 9999,
                    backgroundColor: 'rgba(0,0,0,0.001)',
                    cursor: 'default',
                    userSelect: 'none',
                    WebkitUserSelect: 'none'
                }}
                data-tauri-drag-region
                onMouseDown={() => {
                    getCurrentWindow().startDragging();
                }}
            />
            <BackgroundTaskRunner />
            <ToastContainer />
            <PedalNoticeModal />
            <Navbar />
            <CommandPalette />
            <PedalBanner />
            <main className="flex-1 overflow-hidden flex flex-col relative">
                <Suspense fallback={<PageLoading />}>
                    <Outlet />
                </Suspense>
            </main>
        </div>
    );
}

export default Layout;
