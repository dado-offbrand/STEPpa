#![allow(unused)] // this code is in development, ofc some of it is unused

// Custom scripts
mod types;
mod trajectory;
mod ik;
mod networking;

// Custom creates
use crate::types::*;
use crate::trajectory::*;

// Misc
use networking::HandheldLink;
use std::io::{self, Write};
use std::thread;
use std::time::{Duration, Instant};

// Physics sim (always runs if on laptop in parallel to real robot)
use mujoco_rs::prelude::*;
use mujoco_rs::viewer::MjViewer;

#[derive(Debug, Default)]
struct StickInput {
    lx: f32,
    ly: f32,
    rx: f32,
    ry: f32,
}

fn parse_sticks(packet: &str) -> StickInput {
    let mut input = StickInput::default();

    for pair in packet.trim().split(',') {
        // split_once splits on the FIRST colon, safely ignoring extra colons if any exist
        if let Some((key, val)) = pair.split_once(':') {
            match key.trim() {
                "LX" => input.lx = val.trim().parse().unwrap_or(0.0),
                "LY" => input.ly = val.trim().parse().unwrap_or(0.0),
                "RX" => input.rx = val.trim().parse().unwrap_or(0.0),
                "RY" => input.ry = val.trim().parse().unwrap_or(0.0),
                _ => {} // Ignore ARM, ESTOP, MODE, BTN, etc. for now
            }
        }
    }

    input
}

fn main() {
    print!("Enter handheld IP [default: handtop.local]: ");
    let _ = io::stdout().flush();

    // Handheld connection stuff
    let mut raw_ip = String::new();
    let _ = io::stdin().read_line(&mut raw_ip);
    let host = if raw_ip.trim().is_empty() {
        "handtop.local"
    } else {
        raw_ip.trim()
    };

    // MuJoCo XML loading stuff
    let model = MjModel::from_xml("quadruped_mujoco.xml").expect("Failed to load model");
    let mut data = MjData::new(&model);
    // TODO NOTE THAT MUJOCO XML FILE WAS COPIED TO TARGET DEBUG NEAR EXE.
    // CHANGES TO MAIN FILE WILL NOT CHANGE MUJOCO ENV UNLESS COPIED
    // BACK OVER

    // Quadruped instance
    let mut quad = Quadruped::new();

    let mut viewer = MjViewer::launch_passive(&model, 0)
        .expect("Failed to launch viewer");

    // >500ms without a packet is treated as offline
    let mut link = HandheldLink::new(host, Duration::from_millis(500));
    let mut last_telemetry = Instant::now() - Duration::from_secs(1);
    let mut was_connected = false;

    // MuJoCo timing vars
    let control_dt = Duration::from_millis(10);
    let physics_dt = model.opt().timestep.max(0.001);
    let physics_substeps = ((control_dt.as_secs_f64() / physics_dt).round() as usize).max(1);
    let mut next_tick = Instant::now();

    while (viewer.running()) {
        let tick_start = Instant::now();

        // Networking RX
        if let Some(msg) = link.get_new_message() {
            let sticks: StickInput = parse_sticks(&msg);

            if (sticks.ly > 0.1) {
                quad.forward_vector = -1.0;
            } else if (sticks.ly < -0.1) {
                quad.forward_vector = 1.0;
            } else if (!(quad.forward_vector == 0.0)) {
                quad.forward_vector = 0.0;
            }

            if (sticks.lx > 0.1) {
                quad.side_vector = 1.0;
            } else if (sticks.lx < -0.1) {
                quad.side_vector = -1.0;
            } else if (!(quad.side_vector == 0.0)) {
                quad.side_vector = 0.0;
            }

            // Debug prints for telemetry statistics
            //println!("RX: {}", msg);
            //println!("LX: {}, LY: {}, RX: {}, RY: {}", sticks.lx, sticks.ly, sticks.rx, sticks.ry);
            //println!("forward vector: {}, side vector: {}", quad.forward_vector, quad.side_vector);
            
            // Example packet
            // RX: ARM:0,ESTOP:0,SWING_HGT:0.030,MODE:Stand Up,LX:0.00,LY:0.00,RX:0.00,RY:0.00,BTN:512
        }

        // Networking failsafe
        let connected = link.is_connected();
        if !connected && was_connected {
            println!("WARNING: Handheld connection lost!");
        }
        was_connected = connected;

        // Networking TX
        // TODO TX TELEMETRY IS JUST A FAKE MESSAGE.
        if last_telemetry.elapsed() >= Duration::from_millis(200) {
            last_telemetry = Instant::now();
            link.send_message("FWD:0.15,SIDE:-0.05,HGT:0.220,ROT:0.000,VOLT:18.2,AMP:5.5");
        }

        // Quadruped controller updates
        quad.update();
        let positions: [f32; 12] = quad.get_pose_array();
        
        // Put quadruped data onto MuJoCo data
        // Shoulders
        data.ctrl_mut()[0] = positions[0] as f64;
        data.ctrl_mut()[3] = positions[1] as f64;
        data.ctrl_mut()[6] = positions[2] as f64;
        data.ctrl_mut()[9] = positions[3] as f64;

        // Upper legs
        data.ctrl_mut()[1] = positions[4] as f64;
        data.ctrl_mut()[4] = positions[5] as f64;
        data.ctrl_mut()[7] = positions[6] as f64;
        data.ctrl_mut()[10] = positions[7] as f64;

        // Lower legs
        data.ctrl_mut()[2] = positions[8] as f64;
        data.ctrl_mut()[5] = positions[9] as f64;
        data.ctrl_mut()[8] = positions[10] as f64;
        data.ctrl_mut()[11] = positions[11] as f64;

        // Step MuJoCo data
        for _ in 0..physics_substeps {
            data.step();
        }

        // Sync MuJoCo viewer
        viewer.sync_data(&mut data);
        viewer.render();

        // Sleep remaining time in 10ms
        next_tick += control_dt;
        let now = Instant::now();
        if next_tick > now {
            thread::sleep(next_tick - now);
        } else {
            next_tick = now;
        }


    }
}

struct Quadruped {
    back_left: Leg,
    front_left: Leg,
    front_right: Leg,
    back_right: Leg,
    forward_vector: f32,
    side_vector: f32,
    rotational_vector: f32,
    stride: f32,
    rotational_stride: f32,
}

impl Quadruped {
    pub fn new() -> Self {
        Quadruped {
            back_left: Leg::new("Back Left", 0.0, 0.0, 0.045435, 0.03),
            front_left: Leg::new("Front Left", 0.5, 0.0, 0.045435, 0.01),
            front_right: Leg::new("Front Right", 0.0, 0.0, 0.045435, 0.01),
            back_right: Leg::new("Back Right", 0.5, 0.0, 0.045435, 0.03),
            forward_vector: 0.0,
            side_vector: 0.0,
            rotational_vector: 0.0,
            stride: 0.03,
            rotational_stride: 0.03,
        }
    }

    // Updates every leg in the quadruped for a tick of its state
    pub fn update(&mut self) {
        self.back_left.update(self.forward_vector, self.side_vector, self.stride, self.rotational_vector, self.rotational_stride);
        self.front_left.update(self.forward_vector, self.side_vector, self.stride, self.rotational_vector, self.rotational_stride);
        self.front_right.update(self.forward_vector, self.side_vector, self.stride, self.rotational_vector, self.rotational_stride);
        self.back_right.update(self.forward_vector, self.side_vector, self.stride, self.rotational_vector, self.rotational_stride);
    }

    
    // Allows the pose of the entire robot to be gotten for simulation, logging,
    // etc.
    pub fn get_pose_array(&self) -> [f32; 12] {
        let fl_p = self.front_left.pose.get_pose_rad();
        let fr_p = self.front_right.pose.get_pose_rad();
        let bl_p = self.back_left.pose.get_pose_rad();
        let br_p = self.back_right.pose.get_pose_rad();

        let pose: [f32; 12] = [
            fl_p[0], fr_p[0], bl_p[0], br_p[0],
            fl_p[1], fr_p[1], bl_p[1], br_p[1],
            fl_p[2], fr_p[2], bl_p[2], br_p[2],
        ];

        return pose;
    }
}

struct Leg {
    pose: Pose,
    targs: Target,
    group:String,
    trajectory:CycloidTrajectory3D,
}

impl Leg {
    pub fn new(group: &str, phase_offset: f32, forward_offset: f32, lateral_offset: f32, height_offset: f32) -> Self {
        let pose: Pose = Pose::new(0.0, ik::UN, ik::LN);
        let pose_arr = pose.get_pose_rad();
        let temp_targs: (f32, f32, f32) = ik::leg_fk(pose_arr[0], pose_arr[1], pose_arr[2]);
        // ^ if this fails and panics, I want the entire program to crash and stop sending info
        // to the motor.
        let targs: Target = Target::new(temp_targs.0, temp_targs.1, temp_targs.2);        
        let trajectory: CycloidTrajectory3D = CycloidTrajectory3D::new(phase_offset, forward_offset, lateral_offset, height_offset);

        Leg {
            pose: pose,
            targs: targs,
            group: group.to_string(),
            trajectory: trajectory,
        }
    }

    // Updates the entire leg 
    pub fn update(&mut self, forward_vector: f32, side_vector: f32, stride: f32, rotational_vector: f32, rotational_stride: f32) {
        // current stride
        let cstride: f32 = if forward_vector == 0.0 && side_vector == 0.0 { 0.0 } else { stride };

        // directly under shoulder
        let base_y: f32 = 0.045435;
        let base_x: f32 = 0.0;

        // left and right movement
        // NOTE logically, stride of 0 results in no y movement     
        let stride_y: f32 = cstride * side_vector;
        
        // left legs
        let left_start: f32 = base_y - stride_y;
        let left_end: f32 = base_y + stride_y;
        
        // right legs
        let right_start: f32 = base_y + stride_y;
        let right_end: f32 = base_y - stride_y;

        // forward and backward movement
        let stride_x: f32 = cstride * forward_vector;

        let front_start: f32 = base_x - stride_x;
        let mut front_end_left: f32 = base_x + stride_x;
        let mut front_end_right: f32 = base_x + stride_x;

        if (rotational_vector == -1.0) {
            front_end_left += (rotational_stride);
            front_end_right -= (rotational_stride);
        } else if (rotational_vector == 1.0) {
            front_end_left -= (rotational_stride);
            front_end_right += (rotational_stride);
        }

        // cycle with those ctargs
        let ctargs: (f32, f32, f32) = self.trajectory.cycle(
            front_start, 
            front_end_left, 
            left_start,
            left_end,
            self.trajectory.z_base(),
            self.trajectory.z_base(),
        );

        // update self.targs based off of new targs
        self.targs.set(ctargs.0, ctargs.1, ctargs.2);

        // get new current pose based off of new targs
        let cpose: (f32, f32, f32) = ik::leg_ik(ctargs.0, ctargs.1, ctargs.2).unwrap();
        // when this fails to unwrap the program will crash under a panic. good.
        // the motors will stop receiving commands

        self.pose.set_pose_rad(cpose.0, cpose.1, cpose.2);
    }
}