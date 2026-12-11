import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { useCommentsPanelStore } from './comments-panel-store';
import { dispatchPluginUiAction } from './plugin-runtime';
import { usePluginUiSnapshot } from './plugin-ui';
import { usePlayerStore } from './player-store';
import { useSongShareActions } from './use-song-share-actions';
import type { Song } from '../domain/music';
import { useAddToPlaylistPicker } from '../components/AddToPlaylistPicker';
import { ActionMenuItem } from '../components/ui/ActionMenu';
import type { ContextMenuPoint } from '../components/ui/ContextMenu';

/** 单个歌曲菜单项. 与右键菜单共用同一份定义, 保证各处条目一致. */
export interface SongActionItem {
  id: string;
  label: string;
  disabled?: boolean;
  action: (point?: ContextMenuPoint) => void | Promise<void>;
}

export interface SongActionsOptions {
  /** 插在歌曲通用动作之前的上下文动作 (例如播放队列的「立即播放」). */
  leadingItems?: readonly SongActionItem[];
  /** 追加在最后的上下文动作 (例如播放队列的「从队列中移除」). */
  trailingItems?: readonly SongActionItem[];
  /** 队列内的行不需要「加入播放队列」. */
  includeQueueAction?: boolean;
}

export interface SongActionsResult {
  items: SongActionItem[];
  /** 「添加到歌单」弹层; 宿主必须渲染它, 否则点开菜单后没有选择器. */
  overlay: ReactNode;
}

/**
 * 歌曲操作菜单的唯一来源: 加入队列 / 添加到歌单 / 评论 / 分享 / 插件动作.
 *
 * 每个歌曲行、歌曲页、推荐网格、播放队列与播放条都用它, 避免「三个点」的条目在
 * 各页面各写一遍而互相不一致; 上下文专有的动作通过 `leadingItems` /
 * `trailingItems` 注入.
 *
 * 菜单里没有「播放」和「收藏」: 前者点歌曲本身就是播放, 后者是红心按钮
 * (`FavoriteButton`) 的一键动作, 重复放进菜单只会让条目变得又长又难找.
 */
export function useSongActions(track: Song, options: SongActionsOptions = {}): SongActionsResult {
  const { leadingItems = [], trailingItems = [], includeQueueAction = true } = options;
  const { t } = useTranslation('player');
  const { t: comments } = useTranslation('lyrics', { keyPrefix: 'comments' });
  const addToQueue = usePlayerStore((state) => state.addToQueue);
  const pluginActions = usePluginUiSnapshot().track;
  const addToPlaylist = useAddToPlaylistPicker(track);
  const share = useSongShareActions(track);

  const items: SongActionItem[] = [...leadingItems];
  if (includeQueueAction) {
    items.push({ id: 'queue', label: t('addToQueue'), action: () => addToQueue(track) });
  }
  items.push({
    id: 'add-to-playlist',
    label: addToPlaylist.label,
    disabled: !addToPlaylist.available,
    action: (point) => {
      addToPlaylist.openAt(point ?? { x: 24, y: 24 });
    },
  });
  items.push({
    id: 'comments',
    label: comments('open'),
    action: () => {
      useCommentsPanelStore.getState().open(track);
    },
  });
  items.push({
    id: 'share-public-link',
    label: t('copyPublicSongLink'),
    disabled: !share.available,
    action: () => share.copy('public-link'),
  });
  items.push({
    id: 'share-yaqmc-link',
    label: t('copyYaqmcSongLink'),
    disabled: !share.available,
    action: () => share.copy('yaqmc-link'),
  });
  items.push({
    id: 'share-text',
    label: t('copySongText'),
    disabled: !share.available,
    action: () => share.copy('text'),
  });
  for (const action of pluginActions) {
    items.push({
      id: `plugin:${action.pluginId}:${action.id}`,
      label: action.label,
      action: () => dispatchPluginUiAction(action.pluginId, action.id, 'track'),
    });
  }
  items.push(...trailingItems);

  return { items, overlay: addToPlaylist.menu };
}

/**
 * 把菜单项渲染成 `ActionMenu` 的子节点.
 *
 * 必须是元素数组而非包装组件: `ActionMenu` 用 `Children.map` 给子项注入
 * `onSelect`, 包一层组件就收不到, 菜单关不掉.
 */
export function songActionMenuItems(items: readonly SongActionItem[]) {
  return items.map((item) => (
    <ActionMenuItem
      key={item.id}
      disabled={item.disabled}
      onClick={(event) => item.action({ x: event.clientX, y: event.clientY })}
    >
      {item.label}
    </ActionMenuItem>
  ));
}
