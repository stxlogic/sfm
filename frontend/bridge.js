import { Channel, invoke } from '@tauri-apps/api/core';
import { listen, TauriEvent } from '@tauri-apps/api/event';

const commands = new Set([
    'electron_import_available', 'resolve_electron_import', 'import_electron_network',
    'image_preview', 'app_info', 'open_project_homepage', 'load_config', 'save_config', 'home_directory', 'user_places', 'list_devices', 'device_disk_space', 'mount_device', 'unmount_device', 'list_directory', 'list_recent', 'load_recent_entry', 'list_dashboard', 'recent_supported', 'watch_directories', 'complete_location', 'resolve_mounted_location', 'connect_network',
    'system_file_icon', 'parent_directory', 'open_entry', 'open_with', 'open_with_other', 'open_terminal', 'disk_usage_analyzer', 'start_search', 'next_search', 'cancel_search',
    'filesystem_root', 'entry_properties', 'folder_contents', 'set_entry_executable', 'folder_size', 'cancel_folder_size', 'minimize_window', 'toggle_maximize', 'toggle_fullscreen', 'close_window',
    'create_folder', 'list_document_templates', 'create_document', 'rename_entry', 'delete_supported', 'start_delete', 'cancel_delete',
    'start_copy', 'cancel_copy', 'copy_supported', 'drag_files_out'
]);

window.sfmBridge = Object.freeze({
    invoke(command, args) {
        if (!commands.has(command)) return Promise.reject(new Error('Unsupported command'));
        return invoke(command, args);
    },
    channel(handler) { return new Channel(handler); },
    onDevicesChanged(handler) { return listen('devices-changed', handler); },
    onDirectoryChanged(handler) { return listen('directory-changed', event => handler(event.payload)); },
    async onExternalFileDrag(handler) {
        const events = [
            [TauriEvent.DRAG_ENTER, 'enter'],
            [TauriEvent.DRAG_OVER, 'over'],
            [TauriEvent.DRAG_DROP, 'drop'],
            [TauriEvent.DRAG_LEAVE, 'leave']
        ];
        const target = { kind: 'Webview', label: 'main' };
        const unlisten = await Promise.all(events.map(([event, type]) =>
            listen(event, ({ payload }) => handler({ ...payload, type }), { target })
        ));
        return async () => { await Promise.all(unlisten.map(stop => stop())); };
    }
});
