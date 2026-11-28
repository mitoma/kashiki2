use std::collections::BTreeMap;

use text_buffer::{
    buffer::{BufferChar, CellPosition},
    caret::Caret,
};
use wgpu::{Device, Queue};

use font_rasterizer::{
    glyph_instances::GlyphInstances,
    glyph_vertex_buffer::Direction,
    vector_instances::{InstanceAttributes, InstanceKey, VectorInstances},
};

use crate::{retiring::RetireId, ui::caret_char};

#[derive(PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
pub struct TextInstancesKey {
    c: char,
    position: CellPosition,
}

impl From<BufferChar> for TextInstancesKey {
    fn from(value: BufferChar) -> Self {
        let BufferChar { c, position } = value;
        Self { c, position }
    }
}

impl From<Caret> for TextInstancesKey {
    fn from(value: Caret) -> Self {
        let Caret { position, .. } = value;
        Self {
            c: caret_char(value.caret_type),
            position,
        }
    }
}

impl TextInstancesKey {
    pub(crate) fn to_instance_key(self) -> InstanceKey {
        InstanceKey::Position(self.position.row, self.position.col)
    }

    pub(crate) fn to_preedit_instance_key(self) -> InstanceKey {
        InstanceKey::PreeditPosition(self.position.row, self.position.col)
    }
}

fn retired_instance_key(id: RetireId) -> InstanceKey {
    InstanceKey::Retired(id.value())
}

#[derive(Default)]
pub(crate) struct TextInstances {
    glyph_instances: BTreeMap<char, GlyphInstances>,
    direction: Direction,
}

impl TextInstances {
    pub(crate) fn add(
        &mut self,
        key: TextInstancesKey,
        instance: InstanceAttributes,
        device: &Device,
    ) {
        self.get_or_insert_glyph_instances_mut(&key, device)
            .insert(key.to_instance_key(), instance)
    }

    pub(crate) fn add_preedit(
        &mut self,
        key: TextInstancesKey,
        instance: InstanceAttributes,
        device: &Device,
    ) {
        self.get_or_insert_glyph_instances_mut(&key, device)
            .insert(key.to_preedit_instance_key(), instance)
    }

    fn get_or_insert_glyph_instances_mut(
        &mut self,
        key: &TextInstancesKey,
        device: &Device,
    ) -> &mut GlyphInstances {
        self.glyph_instances.entry(key.c).or_insert_with(|| {
            let mut instances = GlyphInstances::new(key.c, device);
            instances.set_direction(&self.direction);
            instances
        })
    }

    pub(crate) fn get_mut(&mut self, key: &TextInstancesKey) -> Option<&mut InstanceAttributes> {
        if let Some(instances) = self.glyph_instances.get_mut(&key.c) {
            instances.get_mut(&key.to_instance_key())
        } else {
            None
        }
    }

    pub(crate) fn get_mut_preedit(
        &mut self,
        key: &TextInstancesKey,
    ) -> Option<&mut InstanceAttributes> {
        if let Some(instances) = self.glyph_instances.get_mut(&key.c) {
            instances.get_mut(&key.to_preedit_instance_key())
        } else {
            None
        }
    }

    pub(crate) fn remove(&mut self, key: &TextInstancesKey) -> Option<InstanceAttributes> {
        if let Some(instances) = self.glyph_instances.get_mut(&key.c) {
            instances.remove(&key.to_instance_key())
        } else {
            None
        }
    }

    /// 複数のインスタンスを同時に移動する。移動したインスタンスには `f` を適用する。
    /// 移動は同時に行われたものとして扱うので、移動元と移動先が連鎖していても順序は問わない。
    pub(crate) fn move_many<P: Copy>(
        &mut self,
        mut moves: Vec<(TextInstancesKey, TextInstancesKey, P)>,
        device: &Device,
        mut f: impl FnMut(&mut InstanceAttributes, P),
    ) {
        moves.sort_unstable_by_key(|(from, ..)| *from);

        let mut two_phase_moves = Vec::new();
        let mut rest = moves.as_slice();
        while let Some((first, ..)) = rest.first() {
            let c = first.c;
            let group_len = rest.partition_point(|(from, ..)| from.c == c);
            let (group, next) = rest.split_at(group_len);
            rest = next;

            let same_char = group.iter().all(|(_, to, _)| to.c == c);
            let Some(instances) = self.glyph_instances.get_mut(&c) else {
                continue;
            };
            // 移動数がグリフのインスタンス数に比べて少ない場合は個別に移動した方が安い
            if !same_char || group.len() * 8 < instances.len() {
                two_phase_moves.extend(group.iter().map(|(from, to, p)| (from, to, *p)));
                continue;
            }
            instances.remap_keys(|key, instance| {
                let InstanceKey::Position(row, col) = key else {
                    return key;
                };
                let position = CellPosition { row, col };
                match group.binary_search_by(|(from, ..)| from.position.cmp(&position)) {
                    Ok(idx) => {
                        let (_, to, p) = &group[idx];
                        f(instance, *p);
                        to.to_instance_key()
                    }
                    Err(_) => key,
                }
            });
        }

        // 移動元を全て取り除いてから移動先に追加することで、同時に移動したものとして扱う
        let removed: Vec<_> = two_phase_moves
            .into_iter()
            .filter_map(|(from, to, p)| self.remove(from).map(|instance| (to, instance, p)))
            .collect();
        for (to, mut instance, p) in removed {
            f(&mut instance, p);
            self.add(*to, instance, device);
        }
    }

    pub(crate) fn remove_preedit(&mut self, key: &TextInstancesKey) -> Option<InstanceAttributes> {
        if let Some(instances) = self.glyph_instances.get_mut(&key.c) {
            instances.remove(&key.to_preedit_instance_key())
        } else {
            None
        }
    }

    pub(crate) fn retire(&mut self, key: &TextInstancesKey, id: RetireId) {
        if let Some(instances) = self.glyph_instances.get_mut(&key.c)
            && let Some(instance) = instances.remove(&key.to_instance_key())
        {
            instances.insert(retired_instance_key(id), instance);
        }
    }

    pub(crate) fn retire_preedit(&mut self, key: &TextInstancesKey, id: RetireId) {
        if let Some(instances) = self.glyph_instances.get_mut(&key.c)
            && let Some(instance) = instances.remove(&key.to_preedit_instance_key())
        {
            instances.insert(retired_instance_key(id), instance);
        }
    }

    pub(crate) fn get_mut_retired(
        &mut self,
        c: char,
        id: RetireId,
    ) -> Option<&mut InstanceAttributes> {
        self.glyph_instances
            .get_mut(&c)
            .and_then(|instances| instances.get_mut(&retired_instance_key(id)))
    }

    pub(crate) fn remove_retired(&mut self, c: char, id: RetireId) -> Option<InstanceAttributes> {
        self.glyph_instances
            .get_mut(&c)
            .and_then(|instances| instances.remove(&retired_instance_key(id)))
    }

    pub(crate) fn update(&mut self, device: &Device, queue: &Queue) {
        for instances in self.glyph_instances.values_mut() {
            instances.update_buffer(device, queue)
        }
    }

    pub(crate) fn set_direction(&mut self, direction: &Direction) {
        self.direction = *direction;
        for instances in self.glyph_instances.values_mut() {
            instances.set_direction(direction);
        }
    }

    pub(crate) fn to_instances(&self) -> Vec<&GlyphInstances> {
        self.glyph_instances.values().collect()
    }
}

#[derive(Default)]
pub(crate) struct CaretInstances {
    vector_instances: BTreeMap<String, VectorInstances<String>>,
}

impl CaretInstances {
    pub(crate) fn add(
        &mut self,
        key: TextInstancesKey,
        instance: InstanceAttributes,
        device: &Device,
    ) {
        let instances = self
            .vector_instances
            .entry(key.c.to_string())
            .or_insert_with(|| VectorInstances::new(key.c.to_string(), device));
        instances.insert(key.to_instance_key(), instance)
    }

    pub(crate) fn get_mut(&mut self, key: &TextInstancesKey) -> Option<&mut InstanceAttributes> {
        if let Some(instances) = self.vector_instances.get_mut(&key.c.to_string()) {
            instances.get_mut(&key.to_instance_key())
        } else {
            None
        }
    }

    pub(crate) fn remove(&mut self, key: &TextInstancesKey) -> Option<InstanceAttributes> {
        if let Some(instances) = self.vector_instances.get_mut(&key.c.to_string()) {
            instances.remove(&key.to_instance_key())
        } else {
            None
        }
    }

    pub(crate) fn retire(&mut self, key: &TextInstancesKey, id: RetireId) {
        if let Some(instances) = self.vector_instances.get_mut(&key.c.to_string())
            && let Some(instance) = instances.remove(&key.to_instance_key())
        {
            instances.insert(retired_instance_key(id), instance);
        }
    }

    pub(crate) fn get_mut_retired(
        &mut self,
        c: char,
        id: RetireId,
    ) -> Option<&mut InstanceAttributes> {
        self.vector_instances
            .get_mut(&c.to_string())
            .and_then(|instances| instances.get_mut(&retired_instance_key(id)))
    }

    pub(crate) fn remove_retired(&mut self, c: char, id: RetireId) -> Option<InstanceAttributes> {
        self.vector_instances
            .get_mut(&c.to_string())
            .and_then(|instances| instances.remove(&retired_instance_key(id)))
    }

    pub(crate) fn update(&mut self, device: &Device, queue: &Queue) {
        for instances in self.vector_instances.values_mut() {
            instances.update_buffer(device, queue)
        }
    }

    pub(crate) fn to_instances(&self) -> Vec<&VectorInstances<String>> {
        self.vector_instances.values().collect()
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord, Clone)]
pub(crate) enum BorderType {
    // │
    Vertical,
    // ─
    Horizontal,
    // ┌
    TopLeft,
    // ┐
    TopRight,
    // └
    BottomLeft,
    // ┘
    BottomRight,
    /* TODO: ここはこれから使うかな？
    // ├
    LeftVertical,
    // ┤
    RightVertical,
    // ┬
    TopHorizontal,
    // ┴
    BottomHorizontal,
    // ┼
    CenterHorizontalVertical,
     */
}

impl BorderType {
    pub(crate) fn to_key(&self) -> String {
        match self {
            BorderType::Vertical => "vertical".to_string(),
            BorderType::Horizontal => "horizontal".to_string(),
            BorderType::TopLeft => "top_left".to_string(),
            BorderType::TopRight => "top_right".to_string(),
            BorderType::BottomLeft => "bottom_left".to_string(),
            BorderType::BottomRight => "bottom_right".to_string(),
            /*
            BorderType::LeftVertical => "left_vertical".to_string(),
            BorderType::RightVertical => "right_vertical".to_string(),
            BorderType::TopHorizontal => "top_horizontal".to_string(),
            BorderType::BottomHorizontal => "bottom_horizontal".to_string(),
            BorderType::CenterHorizontalVertical => "center_horizontal_vertical".to_string(),
             */
        }
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord, Clone)]
pub(crate) struct BorderFragment {
    pub(crate) border_type: BorderType,
    pub(crate) position: CellPosition,
}

impl BorderFragment {
    pub(crate) fn to_instance_key(&self) -> InstanceKey {
        InstanceKey::Position(self.position.row, self.position.col)
    }
}

#[derive(Default)]
pub(crate) struct BorderInstances {
    vector_instances: BTreeMap<BorderType, VectorInstances<String>>,
}

impl BorderInstances {
    pub(crate) fn add(
        &mut self,
        fragment: BorderFragment,
        instance: InstanceAttributes,
        device: &Device,
    ) {
        let instances = self
            .vector_instances
            .entry(fragment.border_type.clone())
            .or_insert_with(|| VectorInstances::new(fragment.border_type.to_key(), device));
        instances.insert(fragment.to_instance_key(), instance);
    }

    pub(crate) fn get_mut(&mut self, key: &BorderFragment) -> Option<&mut InstanceAttributes> {
        if let Some(instances) = self.vector_instances.get_mut(&key.border_type) {
            instances.get_mut(&key.to_instance_key())
        } else {
            None
        }
    }

    pub(crate) fn update(&mut self, device: &Device, queue: &Queue) {
        for instances in self.vector_instances.values_mut() {
            instances.update_buffer(device, queue)
        }
    }

    pub(crate) fn to_instances(&self) -> Vec<&VectorInstances<String>> {
        self.vector_instances.values().collect()
    }
}
