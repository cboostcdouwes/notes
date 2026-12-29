//! `DistanceSensor.DistanceSensor`: the machine's distance sensors by their port.

use super::machine::{MachineOf005, measured, milliseconds, number, whole};
use super::on_change::{Changes, on_change, readings};
use super::proto::distance_sensor::distance_sensor_server::DistanceSensor;
use super::proto::distance_sensor::{GetDistanceRequest, GetDistanceResponse, Quality};
use crate::{distance, distance_quality};
use ethercat_port::{Description, Reading, TargetId};
use tonic::{Request, Response, Status};

/// The sensor's grade of its distance, which it numbers from 0.
fn quality(grade: i32) -> Quality {
    match grade {
        0 => Quality::Insufficient,
        1 => Quality::Acceptable,
        2 => Quality::Good,
        3 => Quality::Excellent,
        _ => Quality::Unknown,
    }
}

/// The answer from the readings of the distance and its quality. Without a distance, and for a
/// sensor the machine lacks, it is not valid.
fn answer(machine: &Description, period: u64, readings: &[Reading]) -> GetDistanceResponse {
    let known = match readings {
        [distance, grade] => measured(distance).zip(distance.fresh_at).map(|known| (known, number(grade))),
        _ => None,
    };
    let Some(((distance, acquired), grade)) = known else {
        return GetDistanceResponse::default();
    };
    GetDistanceResponse {
        valid: true,
        measurement: whole(distance),
        quality: quality(grade).into(),
        acquired_mono_ms: Some(milliseconds(machine, acquired)),
        age_ms: Some(milliseconds(machine, period.saturating_sub(acquired))),
    }
}

impl MachineOf005 {
    /// The distance and its quality, or nothing for a sensor the machine lacks.
    fn sensor(&self, request: &GetDistanceRequest) -> Vec<TargetId> {
        let machine = self.clients.description();
        let port = request.sensor as usize;
        let both = machine.target(&distance(port)).zip(machine.target(&distance_quality(port)));
        both.map_or_else(Vec::new, |(distance, quality)| vec![distance, quality])
    }
}

#[tonic::async_trait]
impl DistanceSensor for MachineOf005 {
    async fn get_distance(
        &self,
        request: Request<GetDistanceRequest>,
    ) -> Result<Response<GetDistanceResponse>, Status> {
        let (period, readings) = readings(&self.clients, &self.sensor(request.get_ref()));
        Ok(Response::new(answer(self.clients.description(), period, &readings)))
    }

    type GetDistanceChangeStream = Changes<GetDistanceResponse>;

    async fn get_distance_change(
        &self,
        request: Request<GetDistanceRequest>,
    ) -> Result<Response<Self::GetDistanceChangeStream>, Status> {
        let machine = self.clients.description().clone();
        let message = move |period, readings: &[Reading]| answer(&machine, period, readings);
        let shows = |answer: &GetDistanceResponse| (answer.valid, answer.measurement, answer.quality);
        Ok(Response::new(on_change(&self.clients, self.sensor(request.get_ref()), message, shows)))
    }
}
