from pathlib import Path
import re, sys

directory=Path(sys.argv[1])
platform=sys.argv[2]
red=[
    'a_layer_tree_is_walked_and_a_missing_one_asked_for',
    'frame_layers_answer_from_what_bae_sent',
    'pre_render_receives_complete_callback_tables',
    'foreign_slots_must_not_return_text_or_low_addresses_as_data',
]
extra=[
    'host_handles_ignore_a_second_disposal',
    'callback_addresses_are_the_tables_functions',
    'all_host_tables_have_extension_slots',
    'layer_streams_read_what_bae_sent',
    'layers_have_the_streams_of_ae',
    'masks_and_outlines',
    'a_mask_of_shapes_is_told_where_it_is_in_the_layer',
]
if platform == 'Windows':
    red+=['host_rejects_bad_data_in_a_readable_foreign_slot']
    extra+=['host_locks_a_readable_plugin_pointer_without_owning_it','host_rejects_an_unreadable_handle']
for phase,names,expected in [('red',red,'FAILED'),('green',red+extra,'ok')]:
    log=(directory/(phase+'-runner.log')).read_text(encoding='utf-8',errors='replace')
    positions=list(re.finditer(r'^test ([^ \n]+)::([A-Za-z0-9_]+) \.\.\. ',log,re.M))
    assert sorted(x[2] for x in positions)==sorted(names),[x[2] for x in positions]
    for i,found in enumerate(positions):
        chunk=log[found.end():positions[i+1].start() if i+1<len(positions) else None]
        status=re.search(r'^(FAILED|ok)$',chunk,re.M)
        assert status and status[1]==expected,(phase,found[2],chunk[:110])
        if phase=='red':
            assert re.search(r"::"+found[2]+r"'.*panicked at ",log),found[2]
        print(phase,found[2],status[1])
    good,bad=(len(names),0) if expected=='ok' else (0,len(names))
    assert f'test result: {expected}. {good} passed; {bad} failed; 0 ignored;' in log
if platform=='Linux':
    assert (directory/'fmt.log').stat().st_size==0
    assert (directory/'clippy.log').read_text().startswith('0 errors or warnings on changed lines,')
