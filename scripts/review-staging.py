"""Report possible SFM staging leftovers in a folder without changing them."""
import argparse
import json
import os
from pathlib import Path
import stat

PREFIXES = ('.efm-copy-', '.efm-delete-', '.sfm-overwrite-', '.sfm-copy-', '.sfm-archive-', '.sfm-zip-')


def contents_size(path, device):
    metadata = path.lstat()
    if metadata.st_dev != device:
        raise ValueError("Nested filesystem")
    if stat.S_ISREG(metadata.st_mode):
        return metadata.st_size
    if stat.S_ISDIR(metadata.st_mode) and not getattr(metadata, 'st_file_attributes', 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT:
        return sum(contents_size(child, device) for child in path.iterdir())
    return 0


def read_record(path):
    if not stat.S_ISREG(path.lstat().st_mode):
        raise ValueError("Unexpected journal type")
    with path.open('rb') as stream:
        data = stream.read(262145)
    if len(data) > 262144:
        raise ValueError("Oversized journal")
    record = json.loads(data)
    if not isinstance(record, dict):
        raise ValueError("Invalid journal")
    return record


def inventory(folder, recovery):
    records = {}
    if recovery.is_dir():
        for journal in recovery.glob('*.json'):
            try:
                record = read_record(journal)
                workspace = record['workspace']
                if not isinstance(workspace, list):
                    raise ValueError("Invalid workspace")
                records[Path(os.fsdecode(bytes(workspace)))] = str(journal)
            except (OSError, KeyError, TypeError, ValueError) as error:
                yield dict(path=str(journal), error=str(error))
    for path in folder.iterdir():
        if not path.name.startswith(PREFIXES):
            continue
        row = dict(path=str(path), journal='missing')
        try:
            meta = path.lstat()
            row['bytes'] = contents_size(path, meta.st_dev)
            if stat.S_ISDIR(meta.st_mode) and not getattr(meta, 'st_file_attributes', 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT:
                children = {item.name for item in path.iterdir()}
                if path.name.startswith('.efm-delete-'):
                    row['journal'] = records.get(path, 'missing')
                    row['isolated_candidates'] = sorted(children)
                else:
                    row['original_present'] = 'original' in children
                    for name in ('journal.json', 'recovery.json'):
                        if name in children:
                            record = read_record(path / name)
                            row.update(journal=name, committed=record.get('committed'))
            else:
                row['journal'] = 'not a staging directory'
        except (OSError, ValueError, RecursionError) as error:
            row['error'] = str(error)
        yield row


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('folder', type=Path)
    parser.add_argument('--recovery', type=Path, default=Path(os.getenv('XDG_CONFIG_HOME') or Path.home() / '.config') / 'com.stxlogic.sfm/delete-recovery')
    args = parser.parse_args()
    for item in inventory(args.folder.resolve(strict=True), args.recovery):
        print(json.dumps(item))
