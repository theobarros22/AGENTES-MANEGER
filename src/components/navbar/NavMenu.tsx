import { useLayoutEffect, useRef, useState } from 'react';
import { Link, useLocation } from 'react-router-dom';
import { NavigationDropdown } from './NavDropdowns';
import { isActive, getCurrentNavItem, type NavItem } from './constants';
import { useConfigStore } from '../../stores/useConfigStore';

interface NavMenuProps {
    navItems: NavItem[];
}

/**
 * 导航菜单组件 - 独立处理响应式
 *
 * 响应式策略:
 * - ≥ 480px: 文字胶囊放得下时显示文字胶囊，否则显示图标胶囊。
 *   是否放得下按实际渲染宽度测量，而不是固定断点，
 *   因为标签长度随语言变化（例如葡萄牙语、俄语比英文长得多）。
 * - 375px - 480px: 图标+文字下拉
 * - < 375px: 图标下拉
 */
export function NavMenu({ navItems }: NavMenuProps) {
    const location = useLocation();
    const { isMenuItemHidden } = useConfigStore();
    const containerRef = useRef<HTMLDivElement>(null);
    const textMeasureRef = useRef<HTMLDivElement>(null);
    const compactMeasureRef = useRef<HTMLDivElement>(null);
    const [mode, setMode] = useState<'text' | 'compact' | 'icons'>('text');

    // 过滤隐藏的菜单项
    const visibleNavItems = navItems.filter(item => !isMenuItemHidden(item.path));

    // 测量各模式的自然宽度并与可用宽度比较：
    // text = 全部文字；compact = 图标 + 当前页文字；icons = 仅图标。
    // 窗口缩放、切换语言、切换页面或隐藏菜单项时自动重新计算。
    useLayoutEffect(() => {
        const container = containerRef.current;
        const textMeasure = textMeasureRef.current;
        const compactMeasure = compactMeasureRef.current;
        if (!container || !textMeasure || !compactMeasure) return;

        const update = () => {
            const available = container.clientWidth;
            if (textMeasure.scrollWidth <= available) setMode('text');
            else if (compactMeasure.scrollWidth <= available) setMode('compact');
            else setMode('icons');
        };
        update();

        if (typeof ResizeObserver === 'undefined') return;
        const observer = new ResizeObserver(update);
        observer.observe(container);
        observer.observe(textMeasure);
        observer.observe(compactMeasure);
        return () => observer.disconnect();
    }, []);

    const iconPillClass = (active: boolean, withLabel: boolean) => `
        ${withLabel ? 'pl-2.5 pr-3.5 py-2 inline-flex items-center gap-1.5 text-sm font-medium whitespace-nowrap' : 'p-2'}
        rounded-full
        transition-all
        focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-blue-500
        ${active
            ? 'bg-gray-900 text-white shadow-sm dark:bg-white dark:text-gray-900'
            : 'text-gray-700 hover:text-gray-900 hover:bg-gray-200 dark:text-gray-400 dark:hover:text-base-content dark:hover:bg-base-100'
        }
    `;

    const textPillClass = (active: boolean) => `
        px-4 2xl:px-6
        py-2
        rounded-full
        text-sm
        font-medium
        transition-all
        whitespace-nowrap
        inline-flex
        items-center
        gap-1.5
        focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-blue-500
        ${active
            ? 'bg-gray-900 text-white shadow-sm dark:bg-white dark:text-gray-900'
            : 'text-gray-700 hover:text-gray-900 hover:bg-gray-200 dark:text-gray-400 dark:hover:text-base-content dark:hover:bg-base-100'
        }
    `;

    return (
        <div ref={containerRef} className="relative w-full min-w-0 flex justify-center">
            {/* 隐形测量层：与可见胶囊同样式，仅用于计算所需宽度 */}
            <div
                ref={textMeasureRef}
                aria-hidden="true"
                className="absolute left-0 top-0 invisible pointer-events-none w-max flex items-center gap-1 p-1"
            >
                {visibleNavItems.map((item) => (
                    <span key={item.path} className={textPillClass(false)}>
                        <span>{item.label}</span>
                    </span>
                ))}
            </div>
            <div
                ref={compactMeasureRef}
                aria-hidden="true"
                className="absolute left-0 top-0 invisible pointer-events-none w-max flex items-center gap-1 p-1"
            >
                {visibleNavItems.map((item) => {
                    const active = isActive(location.pathname, item.path);
                    return (
                        <span key={item.path} className={iconPillClass(active, active)}>
                            <item.icon className="w-5 h-5" />
                            {active && <span>{item.label}</span>}
                        </span>
                    );
                })}
            </div>

            {/* 文字胶囊 (≥ 480px 且宽度足够) */}
            <nav aria-label="Primary" className={`${mode === 'text' ? 'max-[479px]:hidden flex' : 'hidden'} items-center gap-1 bg-gray-100 dark:bg-base-200 rounded-full p-1`}>
                {visibleNavItems.map((item) => {
                    const active = isActive(location.pathname, item.path);

                    return (
                        <Link
                            key={item.path}
                            to={item.path}
                            draggable="false"
                            aria-current={active ? 'page' : undefined}
                            className={textPillClass(active)}
                        >
                            <span>{item.label}</span>
                        </Link>
                    );
                })}
            </nav>

            {/* 图标胶囊 (≥ 480px 且文字胶囊放不下；空间允许时当前页显示文字) */}
            <nav aria-label="Primary" className={`${mode === 'text' ? 'hidden' : 'max-[479px]:hidden flex'} items-center gap-1 bg-gray-100 dark:bg-base-200 rounded-full p-1`}>
                {visibleNavItems.map((item) => {
                    const active = isActive(location.pathname, item.path);
                    return (
                        <Link
                            key={item.path}
                            to={item.path}
                            draggable="false"
                            aria-label={item.label}
                            aria-current={active ? 'page' : undefined}
                            className={iconPillClass(active, active && mode === 'compact')}
                            title={item.label}
                        >
                            <item.icon className="w-5 h-5" aria-hidden="true" />
                            {active && mode === 'compact' && <span aria-hidden="true">{item.label}</span>}
                        </Link>
                    );
                })}
            </nav>

            {/* 图标+文字下拉 (375px - 480px) */}
            <div className="max-[374px]:hidden min-[480px]:hidden block">
                <NavigationDropdown
                    navItems={visibleNavItems}
                    isActive={(path) => isActive(location.pathname, path)}
                    getCurrentNavItem={() => getCurrentNavItem(location.pathname, visibleNavItems)}
                    onNavigate={() => { }}
                    showLabel={true}
                />
            </div>

            {/* 图标下拉 (< 375px) */}
            <div className="min-[375px]:hidden">
                <NavigationDropdown
                    navItems={visibleNavItems}
                    isActive={(path) => isActive(location.pathname, path)}
                    getCurrentNavItem={() => getCurrentNavItem(location.pathname, visibleNavItems)}
                    onNavigate={() => { }}
                    showLabel={false}
                />
            </div>
        </div>
    );
}
